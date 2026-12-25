//! Disagreements between two claims and the user's own positions (FR-015 to FR-017, FR-055).
//! `brain-core` finds and settles a disagreement; the store records it and never touches the
//! content of the claims. A listing comes oldest first.

use std::collections::BTreeMap;

use brain_core::conflict::{Decision, Disagreement, Reason, Status};
use brain_core::ids::{derive_user_position_claim_id, ClaimId, DisagreementId, PageId};
use brain_core::ports::Timestamp;
use haex_crdt::CrdtTransaction;
use rusqlite::{params, Row};
use uuid::Uuid;

use crate::codec::{enum_text, exists, parse_enum, timestamp, uuid};
use crate::db::Query;
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;
use crate::wiki_repo;

/// What the user holds about some claims, next to them and never in their place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserPosition {
    pub id: Uuid,
    pub text: String,
    pub at: Timestamp,
    /// By id.
    pub about: Vec<ClaimId>,
}

/// Records a disagreement that was just found and marks both claims (FR-015).
pub fn add_disagreement(tx: &mut CrdtTransaction<'_>, found: &Disagreement) -> StoreResult<()> {
    if found.status != Status::Open {
        return Err(invalid("disagreement", "a new disagreement is open"));
    }
    let explanation = match &found.reason {
        Reason::Suggested(explanation) => Some(explanation),
        Reason::DifferentValues | Reason::OppositeStatements | Reason::Unclear => None,
    };
    tx.execute(
        "INSERT INTO disagreement (id, claim_a, claim_b, reason, explanation, certainty, detector,
                                   detected_at, status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'open')",
        params![
            found.id.to_string(),
            found.claims[0].to_string(),
            found.claims[1].to_string(),
            found.reason.as_str(),
            explanation,
            enum_text(&found.certainty),
            enum_text(&found.detector),
            time::to_text(found.detected_at),
        ],
    )?;
    for id in found.claims {
        let mut claim = wiki_repo::claim(tx, id)?;
        claim.dispute();
        wiki_repo::set_standing(tx, &claim)?;
    }
    Ok(())
}

/// Records how the user settled an open disagreement. The user's own words become a user position
/// with the id `position_id`, about both claims (FR-017). The claims' states are the caller's to
/// restate, since they also follow from other disagreements and from the sources.
pub fn save_settlement(
    tx: &mut CrdtTransaction<'_>,
    settled: &Disagreement,
    position_id: Uuid,
) -> StoreResult<()> {
    let (status, decision, reference, reason, at) = match &settled.status {
        Status::Open => return Err(invalid("disagreement", "it is not settled")),
        Status::DismissedAsFalseAlarm { at } => ("dismissed_as_false_alarm", None, None, None, at),
        Status::Decided {
            decision,
            reason,
            at,
        } => {
            let (name, reference) = match decision {
                Decision::Trust(claim) => ("trust", Some(claim.to_string())),
                Decision::HoldBoth => ("hold_both", None),
                Decision::OwnPosition(text) => {
                    add_user_position(tx, position_id, text, *at, &settled.claims)?;
                    ("own_position", Some(position_id.to_string()))
                }
            };
            ("decided", Some(name), reference, Some(reason), at)
        }
    };
    let id = settled.id.to_string();
    let changed = tx.execute(
        "UPDATE disagreement SET status = ?2, decision = ?3, decision_ref = ?4,
                                 decision_reason = ?5, settled_at = ?6
         WHERE id = ?1 AND status = 'open'",
        params![id, status, decision, reference, reason, time::to_text(*at)],
    )?;
    if changed == 0 {
        return Err(not_found("open disagreement", id));
    }
    Ok(())
}

fn add_user_position(
    tx: &mut CrdtTransaction<'_>,
    id: Uuid,
    text: &str,
    at: Timestamp,
    about: &[ClaimId],
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO user_position (id, text, holder, at) VALUES (?1, ?2, 'user', ?3)",
        params![id.to_string(), text, time::to_text(at)],
    )?;
    for claim in about {
        tx.execute(
            "INSERT INTO user_position_claim (id, user_position_id, claim_id)
             VALUES (?1, ?2, ?3)",
            params![
                derive_user_position_claim_id(id, *claim).to_string(),
                id.to_string(),
                claim.to_string(),
            ],
        )?;
    }
    Ok(())
}

const DISAGREEMENT_QUERY: &str = "SELECT d.id, d.claim_a, d.claim_b, d.reason, d.explanation,
        d.certainty, d.detector, d.detected_at, d.status, d.decision, d.decision_ref,
        d.decision_reason, d.settled_at, u.text
     FROM disagreement d LEFT JOIN user_position u ON u.id = d.decision_ref";

fn disagreement_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<Disagreement>> {
    let found: [String; 8] = [
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ];
    let explanation: Option<String> = row.get(4)?;
    let settled: [Option<String>; 5] = [
        row.get(9)?,
        row.get(10)?,
        row.get(11)?,
        row.get(12)?,
        row.get(13)?,
    ];
    Ok((|| {
        let [id, a, b, reason, certainty, detector, detected_at, status] = found;
        let claim = |id: &str| uuid("claim id", id).map(ClaimId::from_uuid);
        Ok(Disagreement {
            id: DisagreementId::from_uuid(uuid("disagreement id", &id)?),
            claims: [claim(&a)?, claim(&b)?],
            reason: reason_from(&reason, explanation)?,
            certainty: parse_enum("certainty", &certainty)?,
            detector: parse_enum("detector", &detector)?,
            detected_at: timestamp("detected_at", &detected_at)?,
            status: status_from(&status, settled)?,
        })
    })())
}

fn reason_from(name: &str, explanation: Option<String>) -> StoreResult<Reason> {
    Ok(match (name, explanation) {
        ("different_values", _) => Reason::DifferentValues,
        ("opposite_statements", _) => Reason::OppositeStatements,
        ("unclear", _) => Reason::Unclear,
        ("suggested", Some(explanation)) => Reason::Suggested(explanation),
        _ => return Err(corrupt("disagreement reason", name)),
    })
}

/// Columns the status does not use are ignored: a merge of two settlements can leave them behind.
fn status_from(
    name: &str,
    [decision, reference, reason, at, own_text]: [Option<String>; 5],
) -> StoreResult<Status> {
    if name == "open" {
        return Ok(Status::Open);
    }
    let at = at.ok_or_else(|| corrupt("settled_at", "missing"))?;
    let at = timestamp("settled_at", &at)?;
    match name {
        "dismissed_as_false_alarm" => Ok(Status::DismissedAsFalseAlarm { at }),
        "decided" => Ok(Status::Decided {
            decision: match (decision.as_deref(), reference, own_text) {
                (Some("trust"), Some(claim), _) => {
                    Decision::Trust(ClaimId::from_uuid(uuid("trusted claim id", &claim)?))
                }
                (Some("hold_both"), ..) => Decision::HoldBoth,
                (Some("own_position"), _, Some(text)) => Decision::OwnPosition(text),
                (other, ..) => return Err(corrupt("decision", other.unwrap_or("missing"))),
            },
            reason: reason.ok_or_else(|| corrupt("decision_reason", "missing"))?,
            at,
        }),
        other => Err(corrupt("disagreement status", other)),
    }
}

fn corrupt(field: &'static str, reason: &str) -> StoreError {
    StoreError::Corrupt {
        field,
        reason: reason.to_owned(),
    }
}

pub fn disagreement(db: &mut impl Query, id: DisagreementId) -> StoreResult<Disagreement> {
    db.query_row(
        &format!("{DISAGREEMENT_QUERY} WHERE d.id = ?1"),
        &[&id.to_string()],
        disagreement_from,
    )?
    .ok_or_else(|| not_found("disagreement", id))?
}

/// The open disagreements, only those of `wiki_id` when one is given.
pub fn open_disagreements(
    db: &mut impl Query,
    wiki_id: Option<Uuid>,
) -> StoreResult<Vec<Disagreement>> {
    db.query_map(
        &format!(
            "{DISAGREEMENT_QUERY}
             WHERE d.status = 'open' AND (?1 IS NULL OR EXISTS (
                 SELECT 1 FROM claim c JOIN page p ON p.id = c.page_id
                 WHERE c.id IN (d.claim_a, d.claim_b) AND p.wiki_id = ?1))
             ORDER BY d.detected_at, d.id"
        ),
        &[&wiki_id.map(|id| id.to_string())],
        disagreement_from,
    )?
    .into_iter()
    .collect()
}

/// Whether an open disagreement names the claim.
pub fn is_disputed(db: &mut impl Query, claim: ClaimId) -> StoreResult<bool> {
    exists(
        db,
        "SELECT 1 FROM disagreement WHERE status = 'open' AND (claim_a = ?1 OR claim_b = ?1)",
        &[&claim.to_string()],
    )
}

/// The user's positions about any claim of `page`.
pub fn user_positions_on_page(db: &mut impl Query, page: PageId) -> StoreResult<Vec<UserPosition>> {
    let rows = db.query_map(
        "SELECT u.id, u.text, u.at, l.claim_id
         FROM user_position u JOIN user_position_claim l ON l.user_position_id = u.id
         WHERE EXISTS (
             SELECT 1 FROM user_position_claim o JOIN claim c ON c.id = o.claim_id
             WHERE o.user_position_id = u.id AND c.page_id = ?1)
         ORDER BY u.at, u.id, l.claim_id",
        &[&page.to_string()],
        |row| {
            Ok([
                row.get::<_, String>(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
            ])
        },
    )?;
    let mut positions: BTreeMap<(Timestamp, Uuid), UserPosition> = BTreeMap::new();
    for [id, text, at, claim] in rows {
        let id = uuid("user position id", &id)?;
        let at = timestamp("user position time", &at)?;
        let claim = ClaimId::from_uuid(uuid("claim id", &claim)?);
        positions
            .entry((at, id))
            .or_insert(UserPosition {
                id,
                text,
                at,
                about: Vec::new(),
            })
            .about
            .push(claim);
    }
    Ok(positions.into_values().collect())
}
