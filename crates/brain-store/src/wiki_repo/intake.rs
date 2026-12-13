//! Persists one intake decision of `brain-core` in one transaction: the proposal with its checks
//! and, when it was integrated, the claim with its first revision, quotes, frames and derivation
//! (FR-005, FR-091). The store records what the checks decided; it decides nothing itself.

use brain_core::actor::Actor;
use brain_core::ids::ClaimId;
use brain_core::intake::{Check, Checked, Content, Disposition, FrameBasis, Proposal, Stage};
use brain_core::lang::UnitTable;
use brain_core::ports::Timestamp;
use rusqlite::{params, Connection, Transaction};
use serde_json::{json, Value};
use uuid::Uuid;

use super::quotes::{insert_accepted, link_quote};
use super::revisions::{append_revision, Author, NewRevision};
use super::{claim, insert_claim, release_as_fact};
use crate::codec::{enum_text, to_json};
use crate::error::{StoreError, StoreResult};
use crate::time;

/// One decision to persist. The ids are chosen by the caller, like the ids of the draft, so that
/// the store stays free of randomness.
#[derive(Debug, Clone)]
pub struct IntakeRecord<'a> {
    pub proposal_id: Uuid,
    /// Id of the first revision, used only when the proposal creates a new claim.
    pub revision_id: Uuid,
    pub proposal: &'a Proposal,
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
            attach_quotes(tx, new.id, checked)?;
            for link in &draft.frames {
                tx.execute(
                    "INSERT INTO claim_frame (claim_id, frame_id, basis) VALUES (?1, ?2, ?3)",
                    params![
                        new.id.to_string(),
                        link.frame.to_string(),
                        basis_text(link.basis)
                    ],
                )?;
            }
            for from in &draft.derived_from {
                tx.execute(
                    "INSERT INTO claim_derivation (claim_id, from_claim_id) VALUES (?1, ?2)",
                    [new.id.to_string(), from.to_string()],
                )?;
            }
            Recorded::NewClaim(new.id)
        }
        Disposition::AttachSupport { to } => {
            claim(tx, *to)?;
            attach_quotes(tx, *to, checked)?;
            Recorded::AttachedSupport { to: *to }
        }
        Disposition::ReleaseExisting { to } => {
            release_as_fact(tx, *to)?;
            attach_quotes(tx, *to, checked)?;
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

fn attach_quotes(tx: &Transaction<'_>, claim: ClaimId, checked: &Checked) -> StoreResult<()> {
    for quote in &checked.quotes {
        insert_accepted(tx, quote)?;
        link_quote(tx, claim, quote.id)?;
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

fn actor_columns(actor: &Actor) -> (&'static str, Option<String>, Option<String>) {
    match actor {
        Actor::User => ("user", None, None),
        Actor::Assistant { model_identity_id } => {
            ("assistant", Some(model_identity_id.to_string()), None)
        }
        Actor::Agent { name, level } => ("agent", Some(name.clone()), Some(enum_text(level))),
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
        .map(|q| json!({ "source_version": q.source_version, "text": q.text, "language": q.language }))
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

fn check_results_json(proposal: &Proposal) -> String {
    let checks = proposal.checks();
    let mut results = json!({
        "source": check_text(checks.source),
        "quote": check_text(checks.quote),
        "validation": check_text(checks.validation),
        "duplicate": check_text(checks.duplicate),
        "frame": check_text(checks.frame),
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

/// Inserts the proposal, or moves an existing one to its new stage. Only the stage columns
/// change; the schema refuses a change of the draft, the actor or a backward stage.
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
    tx.execute(
        "INSERT INTO proposal (id, actor_kind, actor_ref, actor_level, claim_draft, source_ref,
                               stage, check_results, rejection_reason, claim_id, proposed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (id) DO UPDATE SET stage = excluded.stage,
             check_results = excluded.check_results,
             rejection_reason = excluded.rejection_reason, claim_id = excluded.claim_id",
        params![
            record.proposal_id.to_string(),
            kind,
            reference,
            level,
            draft_json(proposal),
            to_json(&sources),
            proposal.stage().as_str(),
            check_results_json(proposal),
            proposal.rejection().map(|rejection| rejection.describe()),
            claim_id.map(|id| id.to_string()),
            time::to_text(record.at),
        ],
    )?;
    Ok(())
}
