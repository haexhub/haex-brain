//! Persists one intake decision of `brain-core` in one transaction: the proposal with its checks
//! and, when it was integrated, the claim with its first revision, quotes, frames and derivation
//! (FR-005, FR-091). The store records what the checks decided; it decides nothing itself.
//! The recorded proposals are read back with their stage and check results, filtered by actor
//! and stage.

use brain_core::actor::Actor;
use brain_core::claim::{duplicate_key, free_text_key};
use brain_core::ids::{
    derive_claim_derivation_id, derive_claim_frame_id, ClaimId, SourceExtractionId,
};
use brain_core::intake::{Check, Checked, Content, Disposition, FrameBasis, Proposal, Stage};
use brain_core::lang::UnitTable;
use brain_core::ports::Timestamp;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde_json::{json, Value};
use uuid::Uuid;

use super::quotes::{insert_accepted, link_quote, QuoteEvidence};
use super::revisions::{append_revision, current_key, Author, NewRevision};
use super::{claim, insert_claim, release_as_fact};
use crate::codec::{actor_columns, actor_from, from_json, timestamp, to_json, uuid};
use crate::db::{Query, Raw};
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;

/// One decision to persist. The ids are chosen by the caller, like the ids of the draft, so that
/// the store stays free of randomness.
#[derive(Debug, Clone)]
pub struct IntakeRecord<'a> {
    pub proposal_id: Uuid,
    /// Id of the first revision, used only when the proposal creates a new claim.
    pub revision_id: Uuid,
    pub proposal: &'a Proposal,
    /// The extraction, excerpt and page of every accepted quote, matched by quote id.
    pub evidence: &'a [QuoteEvidence],
    /// The extractions the quotes were checked against, kept with the proposal so that its
    /// checks can be replayed without the source text (SC-014).
    pub extractions: &'a [SourceExtractionId],
    /// When the decision was recorded.
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// A rejection and its reason, no claim.
    Rejected,
    /// Checked or not yet checked: it waits as a proposal.
    Pending,
    NewClaim(ClaimId),
    /// A repeat of an existing claim: the new quotes support it (FR-004).
    AttachedSupport {
        to: ClaimId,
    },
    /// The user released an existing claim as a fact (FR-058).
    ReleasedExisting {
        to: ClaimId,
    },
}

/// Writes everything of one intake decision atomically. When any write fails, nothing of the
/// decision stays.
pub fn record_decision(
    conn: &mut Connection,
    units: &UnitTable,
    record: &IntakeRecord<'_>,
) -> StoreResult<Recorded> {
    let tx = conn.transaction()?;
    let recorded = write(&tx, units, record)?;
    tx.commit()?;
    Ok(recorded)
}

fn write(
    tx: &Transaction<'_>,
    units: &UnitTable,
    record: &IntakeRecord<'_>,
) -> StoreResult<Recorded> {
    let proposal = record.proposal;
    let (recorded, claim_id) = match proposal.stage() {
        Stage::Integrated => integrate(tx, units, record)?,
        Stage::Rejected => (Recorded::Rejected, None),
        Stage::Checked | Stage::Proposed => (Recorded::Pending, None),
    };
    upsert_proposal(tx, record, claim_id)?;
    Ok(recorded)
}

fn integrate(
    tx: &Transaction<'_>,
    units: &UnitTable,
    record: &IntakeRecord<'_>,
) -> StoreResult<(Recorded, Option<ClaimId>)> {
    let proposal = record.proposal;
    let checked = proposal.checked().ok_or_else(|| StoreError::Corrupt {
        field: "proposal",
        reason: "an integrated proposal has its check results".into(),
    })?;
    let recorded = match &checked.disposition {
        Disposition::NewClaim(new) => {
            validate_frame_links(&mut Raw(tx), &proposal.draft().frames)?;
            insert_claim(tx, new)?;
            let draft = proposal.draft();
            append_revision(
                tx,
                units,
                &NewRevision {
                    id: record.revision_id,
                    claim_id: new.id,
                    parent: None,
                    content: &draft.content,
                    author: Author::of(&draft.actor),
                    reason: &format!("integrated through intake proposal {}", record.proposal_id),
                    at: record.at,
                },
            )?;
            attach_quotes(tx, new.id, checked, record.evidence)?;
            for link in &draft.frames {
                tx.execute(
                    "INSERT INTO claim_frame (id, claim_id, frame_id, basis)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        derive_claim_frame_id(new.id, link.frame).to_string(),
                        new.id.to_string(),
                        link.frame.to_string(),
                        basis_text(link.basis)
                    ],
                )?;
            }
            for from in &draft.derived_from {
                tx.execute(
                    "INSERT INTO claim_derivation (id, claim_id, from_claim_id)
                     VALUES (?1, ?2, ?3)",
                    [
                        derive_claim_derivation_id(new.id, *from).to_string(),
                        new.id.to_string(),
                        from.to_string(),
                    ],
                )?;
            }
            Recorded::NewClaim(new.id)
        }
        Disposition::AttachSupport { to } => {
            claim(&mut Raw(tx), *to)?;
            attach_quotes(tx, *to, checked, record.evidence)?;
            Recorded::AttachedSupport { to: *to }
        }
        Disposition::ReleaseExisting { to } => {
            let target = claim(&mut Raw(tx), *to)?;
            let draft = proposal.draft();
            let checked_key = match &draft.content {
                Content::Structured(value) => duplicate_key(units, target.ty, value),
                Content::FreeText(text) => free_text_key(target.ty, text),
            };
            if current_key(&mut Raw(tx), *to)? != checked_key {
                return Err(invalid(
                    "decision",
                    "the existing claim changed after the duplicate check",
                ));
            }
            release_as_fact(tx, *to)?;
            attach_quotes(tx, *to, checked, record.evidence)?;
            Recorded::ReleasedExisting { to: *to }
        }
    };
    let claim_id = match &recorded {
        Recorded::NewClaim(id)
        | Recorded::AttachedSupport { to: id }
        | Recorded::ReleasedExisting { to: id } => Some(*id),
        Recorded::Rejected | Recorded::Pending => None,
    };
    Ok((recorded, claim_id))
}

fn attach_quotes(
    tx: &Transaction<'_>,
    claim: ClaimId,
    checked: &Checked,
    evidence: &[QuoteEvidence],
) -> StoreResult<()> {
    for quote in &checked.quotes {
        let found = evidence
            .iter()
            .find(|evidence| evidence.quote == quote.id)
            .ok_or_else(|| {
                invalid(
                    "evidence",
                    "every accepted quote needs its evidence excerpt",
                )
            })?;
        insert_accepted(tx, quote, found)?;
        link_quote(tx, claim, quote.id)?;
    }
    Ok(())
}

fn validate_frame_links(
    db: &mut impl Query,
    frames: &[brain_core::intake::FrameLink],
) -> StoreResult<()> {
    for frame in frames {
        let id = frame.frame.to_string();
        let kind: Option<String> =
            db.query_row("SELECT kind FROM page WHERE id = ?1", &[&id], |row| {
                row.get(0)
            })?;
        match kind.as_deref() {
            None => return Err(not_found("frame page", &id)),
            Some("frame") => {}
            Some(_) => return Err(invalid("frame", format!("page {id} is not a frame"))),
        }
    }
    Ok(())
}

fn basis_text(basis: FrameBasis) -> &'static str {
    match basis {
        FrameBasis::StatedBySource => "stated_by_source",
        FrameBasis::Inferred => "inferred",
    }
}

fn check_text(check: Check) -> &'static str {
    match check {
        Check::NotRun => "not_run",
        Check::Passed => "passed",
        Check::Failed => "failed",
        Check::NotApplicable => "not_applicable",
        Check::UserReleased => "user_released",
    }
}

fn content_json(content: &Content) -> Value {
    match content {
        Content::Structured(value) => json!({ "structured": value }),
        Content::FreeText(text) => json!({ "free_text": text }),
    }
}

fn draft_json(proposal: &Proposal) -> String {
    let draft = proposal.draft();
    let frames: Vec<Value> = draft
        .frames
        .iter()
        .map(|link| json!({ "frame": link.frame, "basis": basis_text(link.basis) }))
        .collect();
    let quotes: Vec<Value> = draft
        .quotes
        .iter()
        .map(|q| {
            json!({
                "source_version": q.source_version,
                "source_extraction": q.source_extraction,
                "text": q.text,
                "language": q.language
            })
        })
        .collect();
    to_json(&json!({
        "claim_id": draft.claim_id,
        "page_id": draft.page_id,
        "type": draft.ty,
        "content": content_json(&draft.content),
        "position": draft.position,
        "quotes": quotes,
        "frame_independent": draft.frame_independent,
        "frames": frames,
        "derived": draft.derived,
        "derived_from": draft.derived_from,
        "release": draft.release,
    }))
}

fn check_results_json(proposal: &Proposal, extractions: &[SourceExtractionId]) -> String {
    let checks = proposal.checks();
    let mut results = json!({
        "source": check_text(checks.source),
        "quote": check_text(checks.quote),
        "validation": check_text(checks.validation),
        "duplicate": check_text(checks.duplicate),
        "frame": check_text(checks.frame),
        "extractions": extractions,
        "quotes": verified_quotes_json(proposal),
    });
    if let Some(checked) = proposal.checked() {
        results["flags"] = json!(checked
            .flags
            .iter()
            .map(|flag| format!("{flag:?}"))
            .collect::<Vec<_>>());
        results["released_over"] = json!(checked
            .released_over
            .iter()
            .map(|failures| failures.iter().map(ToString::to_string).collect::<Vec<_>>())
            .collect::<Vec<_>>());
    }
    if let Some(rejection) = proposal.rejection() {
        results["rejected_by"] = json!(format!("{:?}", rejection.check));
    }
    to_json(&results)
}

/// The quotes the checks verified, with their extraction, span and verifier.
fn verified_quotes_json(proposal: &Proposal) -> Value {
    let quotes = &proposal.checks().verified_quotes;
    json!(quotes
        .iter()
        .map(|quote| {
            let span = quote.verified.normalized_span();
            json!({
                "quote_id": quote.id,
                "source_version": quote.source_version,
                "extraction_id": quote.source_extraction,
                "outcome": "verified",
                "normalized_start": span.start(),
                "normalized_end": span.end(),
                "verifier_version": quote.verified.verifier_version(),
            })
        })
        .collect::<Vec<_>>())
}

/// Inserts the proposal, or moves an existing one to its new stage. Only the stage columns
/// change; the schema refuses a change of the draft, the actor or a backward stage.
type ProposalIdentity = (String, Option<String>, Option<String>, String, String);

fn upsert_proposal(
    tx: &Transaction<'_>,
    record: &IntakeRecord<'_>,
    claim_id: Option<ClaimId>,
) -> StoreResult<()> {
    let proposal = record.proposal;
    let draft = proposal.draft();
    let (kind, reference, level) = actor_columns(&draft.actor);
    let mut sources: Vec<String> = Vec::new();
    for quote in &draft.quotes {
        let id = quote.source_version.to_string();
        if !sources.contains(&id) {
            sources.push(id);
        }
    }
    let id = record.proposal_id.to_string();
    let draft = draft_json(proposal);
    let source_ref = to_json(&sources);
    let identity: Option<ProposalIdentity> = tx
        .query_row(
            "SELECT actor_kind, actor_ref, actor_level, claim_draft, source_ref
             FROM proposal WHERE id = ?1",
            [&id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    match identity {
        Some(identity)
            if identity
                == (
                    kind.to_owned(),
                    reference.clone(),
                    level.clone(),
                    draft.clone(),
                    source_ref.clone(),
                ) =>
        {
            tx.execute(
                "UPDATE proposal SET stage = ?2, check_results = ?3,
                                      rejection_reason = ?4, claim_id = ?5
                 WHERE id = ?1",
                params![
                    id,
                    proposal.stage().as_str(),
                    check_results_json(proposal, record.extractions),
                    proposal.rejection().map(|rejection| rejection.describe()),
                    claim_id.map(|claim| claim.to_string()),
                ],
            )?;
        }
        Some(_) => {
            return Err(invalid(
                "proposal_id",
                "the id already belongs to a different proposal",
            ));
        }
        None => {
            tx.execute(
                "INSERT INTO proposal (id, actor_kind, actor_ref, actor_level, claim_draft, source_ref,
                                       stage, check_results, rejection_reason, claim_id, proposed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id,
                    kind,
                    reference,
                    level,
                    draft,
                    source_ref,
                    proposal.stage().as_str(),
                    check_results_json(proposal, record.extractions),
                    proposal.rejection().map(|rejection| rejection.describe()),
                    claim_id.map(|claim| claim.to_string()),
                    time::to_text(record.at),
                ],
            )?;
        }
    }
    Ok(())
}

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
    let rows = db.query_map(
        "SELECT id, actor_kind, actor_ref, actor_level, stage, check_results, rejection_reason,
                claim_id, proposed_at
         FROM proposal
         WHERE (?1 IS NULL OR actor_kind = ?1) AND (?2 IS NULL OR actor_ref = ?2)
           AND (?3 IS NULL OR stage = ?3)
         ORDER BY id",
        params![kind, name, stage.map(|s| s.as_str())],
        |row| {
            Ok((
                [
                    row.get::<_, String>(0)?,
                    row.get(1)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(8)?,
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
            |([id, kind, stage, checks, at], [reference, level, reason, claim])| {
                Ok(StoredProposal {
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
                })
            },
        )
        .collect()
}
