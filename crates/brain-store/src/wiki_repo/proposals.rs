//! The recorded proposals read back with their stage and check results, filtered by actor and
//! stage, or one with its draft and what its checks rested on.

use brain_core::actor::Actor;
use brain_core::ids::{ClaimId, QuoteId, SourceExtractionId};
use brain_core::intake::{Check, Draft, Stage};
use brain_core::ports::Timestamp;
use rusqlite::{params, ToSql};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::browse::claims_citing_quote;
use super::draft::draft_from;
use super::intake::{Recorded, ATTACH_SUPPORT, NEW_CLAIM, RELEASE_EXISTING};
use super::revisions::revisions;
use crate::codec::{actor_from, exists, from_json, timestamp, uuid};
use crate::db::Query;
use crate::error::{not_found, StoreError, StoreResult};
use crate::history_removal::removal_marker;

/// Whose proposals a listing holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MadeBy<'a> {
    Anyone,
    /// The assistant, with any model identity.
    Assistant,
    /// The agent with this name, at any level.
    Agent(&'a str),
}

/// A recorded proposal with its stage and check results.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredProposal {
    pub id: Uuid,
    pub actor: Actor,
    pub stage: Stage,
    pub check_results: Value,
    pub rejection_reason: Option<String>,
    pub claim_id: Option<ClaimId>,
    pub proposed_at: Timestamp,
}

/// The proposals made by `made_by`, only those at `stage` when one is given, by id.
pub fn proposals(
    db: &mut impl Query,
    made_by: MadeBy<'_>,
    stage: Option<Stage>,
) -> StoreResult<Vec<StoredProposal>> {
    let (kind, name) = match made_by {
        MadeBy::Anyone => (None, None),
        MadeBy::Assistant => (Some("assistant"), None),
        MadeBy::Agent(name) => (Some("agent"), Some(name)),
    };
    let stage = stage.map(|stage| stage.as_str());
    let found = select(db, params![kind, name, stage, None::<String>])?;
    Ok(found.into_iter().map(|(proposal, _)| proposal).collect())
}

/// A proposal with everything a replay needs of it (SC-014).
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedIntake {
    pub proposal: StoredProposal,
    /// `None` when content it repeats was permanently removed (FR-061).
    pub draft: Option<Draft>,
    /// The free text a model read the content of the draft from.
    pub read_from: Option<String>,
    /// The outputs given for the proposal, in the order given. Empty also for a proposal from
    /// before they were named.
    pub model_records: Vec<Uuid>,
    /// The extractions the quotes were checked against.
    pub extractions: Vec<SourceExtractionId>,
    /// What became of it, as `record_decision` reported it. `None` for a proposal from before the
    /// disposition was recorded, once its draft was removed.
    pub recorded: Option<Recorded>,
    /// The quotes the claim got from it.
    pub quotes: Vec<QuoteId>,
    /// The pairs of claims the check found disagreeing.
    pub disagreements: Vec<[ClaimId; 2]>,
}

#[derive(Deserialize)]
struct CheckResults {
    #[serde(default)]
    model_records: Vec<Uuid>,
    extractions: Vec<SourceExtractionId>,
    /// The verified ones, also those that do not support the claim.
    quotes: Vec<VerifiedJson>,
    /// Absent in a proposal from before it was recorded, like `disposition`.
    accepted: Option<Vec<QuoteId>>,
    disposition: Option<String>,
    #[serde(default)]
    findings: Vec<FindingJson>,
}

#[derive(Deserialize)]
struct VerifiedJson {
    quote_id: QuoteId,
}

#[derive(Deserialize)]
struct FindingJson {
    kind: String,
    claims: [ClaimId; 2],
}

pub fn recorded_intake(db: &mut impl Query, id: Uuid) -> StoreResult<RecordedIntake> {
    let none = None::<String>;
    let (proposal, draft) = select(db, params![none, none, none, id.to_string()])?
        .pop()
        .ok_or_else(|| not_found("proposal", id))?;
    let checks = CheckResults::deserialize(&proposal.check_results).map_err(|error| {
        StoreError::Corrupt {
            field: "check results",
            reason: error.to_string(),
        }
    })?;
    let mut draft = draft_from(&draft, proposal.actor.clone())?;
    if let Some((given, _)) = &draft {
        if repeats_removed(db, given, proposal.claim_id)? {
            draft = None;
        }
    }
    let recorded = recorded(&proposal, checks.disposition.as_deref(), draft.as_ref())?;
    let (draft, read_from) = draft.unzip();
    let mut quotes = Vec::new();
    if let Some(claim) = proposal.claim_id {
        quotes = match checks.accepted {
            Some(accepted) => accepted,
            None => {
                let mut cited = Vec::new();
                for VerifiedJson { quote_id } in checks.quotes {
                    if claims_citing_quote(db, quote_id)?.contains(&claim) {
                        cited.push(quote_id);
                    }
                }
                cited
            }
        };
    }
    Ok(RecordedIntake {
        proposal,
        draft,
        read_from: read_from.flatten(),
        model_records: checks.model_records,
        extractions: checks.extractions,
        recorded,
        quotes,
        disagreements: checks
            .findings
            .iter()
            .filter(|finding| finding.kind == "disagreement")
            .map(|finding| finding.claims)
            .collect(),
    })
}

/// Whether the draft holds text that was permanently removed. A row that arrives behind the removal
/// keeps its draft until the host next applies the pending removals.
fn repeats_removed(
    db: &mut impl Query,
    draft: &Draft,
    claim: Option<ClaimId>,
) -> StoreResult<bool> {
    for quote in &draft.quotes {
        if removal_marker(db, &quote.source_version.to_string())?.is_some() {
            return Ok(true);
        }
    }
    let Some(claim) = claim else {
        return Ok(false);
    };
    let has_removed = exists(
        db,
        "SELECT 1 FROM claim_revision r JOIN removed_content m ON m.id = r.id WHERE r.claim_id = ?1",
        &[&claim.to_string()],
    )?;
    Ok(has_removed && !is_in_history(db, claim, draft)?)
}

/// Whether a revision that was not removed says what the draft says, held by the same person on the
/// same date: a holder or a date that only a removed revision had is removed content too.
fn is_in_history(db: &mut impl Query, claim: ClaimId, draft: &Draft) -> StoreResult<bool> {
    Ok(revisions(db, claim)?.iter().any(|revision| {
        revision.content == draft.content
            && revision.position.as_ref() == draft.free_text_position()
    }))
}

/// The proposals of claims with a removed revision whose draft no remaining revision repeats, each
/// with such a removed revision. What a removed revision said is gone, so a draft that only differs
/// from the remaining ones counts as a copy of it. A device decides by the history it has: one that
/// removes before it receives an equal revision clears the draft for good, and the claim keeps the text.
pub(crate) fn drafts_of_removed_revisions(
    db: &mut impl Query,
) -> StoreResult<Vec<(String, String)>> {
    let drafts: Vec<(String, String, String, String)> = db.query_map(
        "SELECT p.id, min(m.id), p.claim_id, p.claim_draft FROM proposal p
         JOIN claim_revision r ON r.claim_id = p.claim_id
         JOIN removed_content m ON m.id = r.id AND m.kind = 'claim_revision'
         WHERE p.claim_draft <> '{}'
         GROUP BY p.id ORDER BY p.id",
        &[],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let mut found = Vec::new();
    for (proposal, removed, claim, draft) in drafts {
        let claim = ClaimId::from_uuid(uuid("claim id", &claim)?);
        // Who proposed it does not matter here.
        if let Some((draft, _)) = draft_from(&draft, Actor::User)? {
            if !is_in_history(db, claim, &draft)? {
                found.push((proposal, removed));
            }
        }
    }
    Ok(found)
}

fn recorded(
    proposal: &StoredProposal,
    disposition: Option<&str>,
    draft: Option<&(Draft, Option<String>)>,
) -> StoreResult<Option<Recorded>> {
    let to = match (proposal.stage, proposal.claim_id) {
        (Stage::Rejected, _) => return Ok(Some(Recorded::Rejected)),
        (Stage::Integrated, Some(claim)) => claim,
        _ => return Ok(Some(Recorded::Pending)),
    };
    let released = proposal.check_results["validation"] == Check::UserReleased.as_str();
    let disposition = disposition.or_else(|| {
        let (draft, _) = draft?;
        Some(match draft.claim_id == to {
            true => NEW_CLAIM,
            false if released => RELEASE_EXISTING,
            false => ATTACH_SUPPORT,
        })
    });
    Ok(match disposition {
        None => None,
        Some(NEW_CLAIM) => Some(Recorded::NewClaim(to)),
        Some(ATTACH_SUPPORT) => Some(Recorded::AttachedSupport { to }),
        Some(RELEASE_EXISTING) => Some(Recorded::ReleasedExisting { to }),
        Some(other) => {
            return Err(StoreError::Corrupt {
                field: "disposition",
                reason: other.to_owned(),
            })
        }
    })
}

/// The proposals of this actor kind, actor, stage and id, each only when it is given, with the
/// JSON of their draft.
fn select(
    db: &mut impl Query,
    filter: &[&dyn ToSql],
) -> StoreResult<Vec<(StoredProposal, String)>> {
    let rows = db.query_map(
        "SELECT id, actor_kind, actor_ref, actor_level, stage, check_results, rejection_reason,
                claim_id, proposed_at, claim_draft
         FROM proposal
         WHERE (?1 IS NULL OR actor_kind = ?1) AND (?2 IS NULL OR actor_ref = ?2)
           AND (?3 IS NULL OR stage = ?3) AND (?4 IS NULL OR id = ?4)
         ORDER BY id",
        filter,
        |row| {
            Ok((
                [
                    row.get::<_, String>(0)?,
                    row.get(1)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(8)?,
                    row.get(9)?,
                ],
                [
                    row.get::<_, Option<String>>(2)?,
                    row.get(3)?,
                    row.get(6)?,
                    row.get(7)?,
                ],
            ))
        },
    )?;
    rows.into_iter()
        .map(
            |([id, kind, stage, checks, at, draft], [reference, level, reason, claim])| {
                let proposal = StoredProposal {
                    id: uuid("proposal id", &id)?,
                    actor: actor_from(&kind, reference, level)?,
                    stage: Stage::parse(&stage).ok_or_else(|| StoreError::Corrupt {
                        field: "proposal stage",
                        reason: stage.clone(),
                    })?,
                    check_results: from_json("check results", &checks)?,
                    rejection_reason: reason,
                    claim_id: claim
                        .map(|c| uuid("claim id", &c).map(ClaimId::from_uuid))
                        .transpose()?,
                    proposed_at: timestamp("proposed_at", &at)?,
                };
                Ok((proposal, draft))
            },
        )
        .collect()
}
