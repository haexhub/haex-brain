//! Replaying an intake (SC-014, FR-043): the same proposal, decision and wiki changes as then, from
//! what was recorded. There is no port here, so nothing is fetched and no model is called.
//!
//! What the models said is read again, and must give the recorded content. The outcomes of the
//! source, quote and other checks are the recorded ones with their time and verifier: the text of
//! the source is not kept, so they are no fresh verification. Everything is read anew for each
//! replay, so content that was permanently removed since reads "removed" (FR-061).

use brain_core::actor::Actor;
use brain_core::claim::StructuredValue;
use brain_core::conflict::{Disagreement, Reason, Status};
use brain_core::ids::{ClaimId, DisagreementId, SourceExtractionId};
use brain_core::intake::{check_attribution, Content, Draft, Stage};
use brain_kb::access::require_own;
use brain_store::db::Query;
use brain_store::disagreement_repo::disagreement;
use brain_store::history_removal::{removal_marker, RemovedMarker};
use brain_store::model_repo::{model_record, ModelRecord};
use brain_store::source_repo::{extraction, source_version, StoredExtraction, StoredSourceVersion};
use brain_store::wiki_repo::{self, QuoteRef, Recorded, RecordedIntake, StoredRevision};
use uuid::Uuid;

use crate::error::{RunError, RunResult};
use crate::intake_runner::answers;
pub use crate::intake_runner::answers::Conflict;
use crate::intake_runner::prompts;

#[derive(Debug, Clone, PartialEq)]
pub struct IntakeReplay {
    /// The proposal with its actor, stage and check results as recorded.
    pub intake: RecordedIntake,
    /// Why a checked proposal was not integrated, when the actor may integrate.
    pub not_integrated: Option<String>,
    /// What the models said, in the order they were asked.
    pub outputs: Vec<Replayed<ModelOutput>>,
    /// The fingerprints of the sources the quotes were checked against.
    pub sources: Vec<Replayed<CheckedSource>>,
    /// The changes of the wiki, as they were made.
    pub changes: Changes,
}

/// A part of the intake, or that it was permanently removed since.
#[derive(Debug, Clone, PartialEq)]
pub enum Replayed<T> {
    Present(Box<T>),
    Removed(RemovedMarker),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelOutput {
    pub record: ModelRecord,
    pub said: Said,
}

/// Always in a [`ModelOutput`], which is boxed.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum Said {
    /// The structure of the text, or that it has none.
    Structure(Option<StructuredValue>),
    /// The conflicts it named, by the number of the claim in the question.
    Conflicts(Vec<Conflict>),
    /// Not in the form that was asked for, so it was left out.
    Unusable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedSource {
    pub version: StoredSourceVersion,
    pub extraction: StoredExtraction,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Changes {
    /// The first revision of a new claim; `None` also when it was permanently removed.
    pub revision: Option<StoredRevision>,
    /// The quotes that support the claim through this proposal, as they were verified then.
    pub quotes: Vec<QuoteRef>,
    /// The disagreements that were found, open as they were then.
    pub disagreements: Vec<Disagreement>,
}

/// Replays the intake of `proposal`. It shows quotes and what models said, so it is not for agents
/// (FR-076).
pub fn replay_intake(
    db: &mut impl Query,
    caller: &Actor,
    proposal: Uuid,
) -> RunResult<IntakeReplay> {
    require_own(caller, "replay an intake")?;
    let intake = wiki_repo::recorded_intake(db, proposal)?;
    let mut outputs = Vec::new();
    for id in &intake.model_records {
        outputs.push(output(db, *id, &intake)?);
    }
    let mut sources = Vec::new();
    for id in &intake.extractions {
        sources.push(match removal_marker(db, &id.to_string())? {
            Some(marker) => Replayed::Removed(marker),
            None => source(db, *id)?,
        });
    }
    let changes = match intake.proposal.claim_id {
        Some(claim) => changes(db, &intake, claim)?,
        None => Changes::default(),
    };
    Ok(IntakeReplay {
        not_integrated: intake.draft.as_ref().and_then(|draft| {
            let may_integrate = !matches!(draft.actor, Actor::Agent { .. });
            (intake.proposal.stage == Stage::Checked && may_integrate)
                .then(|| check_attribution(draft.ty, draft.free_text_position()))?
                .err()
                .map(|error| error.to_string())
        }),
        intake,
        outputs,
        sources,
        changes,
    })
}

/// An extraction that another device made of a version removed here has no marker of its own.
fn source(db: &mut impl Query, id: SourceExtractionId) -> RunResult<Replayed<CheckedSource>> {
    let extraction = extraction(db, id)?;
    let version = extraction.source_version;
    Ok(match removal_marker(db, &version.to_string())? {
        Some(marker) => Replayed::Removed(marker),
        None => Replayed::Present(Box::new(CheckedSource {
            version: source_version(db, version)?,
            extraction,
        })),
    })
}

/// The removal that reaches the output `id`. One that arrives behind the removal of content it was
/// made from has no marker of its own yet.
fn output_removal(db: &mut impl Query, id: Uuid) -> RunResult<Option<RemovedMarker>> {
    if let Some(marker) = removal_marker(db, &id.to_string())? {
        return Ok(Some(marker));
    }
    for content in model_record(db, id)?.made_from {
        if let Some(marker) = removal_marker(db, &content.id().to_string())? {
            return Ok(Some(marker));
        }
    }
    Ok(None)
}

/// Reads an output again, as at the intake.
fn output(
    db: &mut impl Query,
    id: Uuid,
    intake: &RecordedIntake,
) -> RunResult<Replayed<ModelOutput>> {
    if let Some(marker) = output_removal(db, id)? {
        return Ok(Replayed::Removed(marker));
    }
    let record = model_record(db, id)?;
    let said = if record.purpose == prompts::STRUCTURE.purpose {
        let structure = answers::structure(&record.output);
        let gives = structure.as_ref().ok().and_then(Option::as_ref);
        if !agrees(gives, intake) {
            return Err(RunError::Diverged(record.id));
        }
        structure.map(Said::Structure)
    } else {
        answers::conflicts(&record.output).map(Said::Conflicts)
    };
    Ok(Replayed::Present(Box::new(ModelOutput {
        said: said.unwrap_or(Said::Unusable),
        record,
    })))
}

/// Whether the recorded draft has the content a model gave, and that of the caller when it gave
/// none. The holder of a position is never the model's.
fn agrees(gives: Option<&StructuredValue>, intake: &RecordedIntake) -> bool {
    let Some(Draft { content, .. }) = &intake.draft else {
        return true;
    };
    match (gives, content) {
        (Some(given), Content::Structured(value)) => {
            // The draft was read back from JSON, which can move a number by its last digit.
            let json = serde_json::to_string(given).expect("a structure has a JSON form");
            let given: Option<StructuredValue> = serde_json::from_str(&json).ok();
            let given = given.map(|given| StructuredValue {
                position: value.position.clone(),
                ..given
            });
            intake.read_from.is_some() && given.as_ref() == Some(value)
        }
        (None, Content::FreeText(_)) => intake.read_from.is_none(),
        _ => false,
    }
}

fn changes(db: &mut impl Query, intake: &RecordedIntake, claim: ClaimId) -> RunResult<Changes> {
    let mut changes = Changes::default();
    for quote in &intake.quotes {
        changes.quotes.push(wiki_repo::quote(db, *quote)?);
    }
    if matches!(intake.recorded, Some(Recorded::NewClaim(_))) {
        changes.revision = wiki_repo::revisions(db, claim)?
            .into_iter()
            .find(|revision| revision.parent.is_none());
    }
    for [a, b] in &intake.disagreements {
        let mut found = disagreement(db, DisagreementId::between(*a, *b))?;
        found.status = Status::Open;
        if let Reason::Suggested {
            explanation,
            record: Some(record),
        } = &mut found.reason
        {
            if output_removal(db, *record)?.is_some() {
                explanation.clear();
            }
        }
        changes.disagreements.push(found);
    }
    Ok(changes)
}
