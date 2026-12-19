//! `brain intake propose <file>`: offers the claim of a TOML file to the model-free intake and
//! prints the stage and the check results; an integrated claim is printed with its provenance.
//!
//! ```toml
//! expert = "Physik"
//! page = "Pendel"
//! type = "measured_value"
//! frame_independent = true
//!
//! [structured]
//! subject = { kind = "surface", value = "Pendel" }
//! property = { kind = "term", value = "mass" }
//! value = { kind = "measure", value = { value = 0.5, unit = "kg" } }
//!
//! [[quotes]]
//! source = "pendel.txt"
//! text = "…"
//! language = "de"
//! ```
//!
//! `free_text` replaces `structured`; a quote from a repository adds `revision` and `path`.

use std::path::Path;

use brain_core::actor::Actor;
use brain_core::claim::{ClaimType, FactRelease, Position, StructuredValue};
use brain_core::ids::{ClaimId, RepositoryPath};
use brain_core::intake::{Check, Content, FrameBasis, FrameLink};
use brain_kb::json::claim_json;
use brain_kb::pages::find_page;
use brain_kb::propose::{propose, ProposalInput, ProposalOutcome, QuoteInput};
use brain_kb::read::where_from;
use brain_kb::sources::RepositoryFile;
use brain_store::wiki_repo::Recorded;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::{CliError, CliResult};
use crate::host::Host;
use crate::output::Report;
use crate::render::claim_text;
use crate::sources::request;

#[cfg(test)]
#[path = "intake_tests.rs"]
mod intake_tests;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposalFile {
    expert: String,
    page: String,
    #[serde(rename = "type")]
    ty: ClaimType,
    structured: Option<StructuredValue>,
    free_text: Option<String>,
    position: Option<Position>,
    #[serde(default)]
    frame_independent: bool,
    #[serde(default)]
    frames: Vec<FrameEntry>,
    #[serde(default)]
    derived: bool,
    #[serde(default)]
    derived_from: Vec<Uuid>,
    release: Option<FactRelease>,
    #[serde(default)]
    quotes: Vec<QuoteEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameEntry {
    /// Title of a frame page in the same wiki.
    page: String,
    /// The frame was inferred rather than stated by the source.
    #[serde(default)]
    inferred: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QuoteEntry {
    source: String,
    text: String,
    language: String,
    revision: Option<String>,
    path: Option<String>,
}

fn read_file(path: &Path) -> CliResult<ProposalFile> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| CliError::usage(format!("cannot read {}: {error}", path.display())))?;
    toml::from_str(&text)
        .map_err(|error| CliError::usage(format!("invalid proposal {}: {error}", path.display())))
}

fn content(file: &ProposalFile) -> CliResult<Content> {
    match (&file.structured, &file.free_text) {
        (Some(value), None) => Ok(Content::Structured(value.clone())),
        (None, Some(text)) => Ok(Content::FreeText(text.clone())),
        _ => Err(CliError::usage(
            "a proposal has either `structured` or `free_text`",
        )),
    }
}

fn quote(entry: &QuoteEntry) -> CliResult<QuoteInput> {
    let file = match (&entry.revision, &entry.path) {
        (Some(revision), Some(path)) => Some(RepositoryFile {
            revision: revision.clone(),
            path: RepositoryPath::parse(path)
                .map_err(|error| CliError::usage(format!("path {path:?}: {error}")))?,
        }),
        (None, None) => None,
        _ => {
            return Err(CliError::usage(
                "a repository quote needs both `revision` and `path`",
            ))
        }
    };
    Ok(QuoteInput {
        source: request(&entry.source, file),
        text: entry.text.clone(),
        language: entry.language.clone(),
    })
}

fn input(host: &Host, file: &ProposalFile) -> CliResult<ProposalInput> {
    let page = find_page(&host.conn, &Actor::User, &file.expert, &file.page)?;
    let mut frames = Vec::new();
    for frame in &file.frames {
        frames.push(FrameLink {
            frame: find_page(&host.conn, &Actor::User, &file.expert, &frame.page)?.id,
            basis: if frame.inferred {
                FrameBasis::Inferred
            } else {
                FrameBasis::StatedBySource
            },
        });
    }
    Ok(ProposalInput {
        page: page.id,
        ty: file.ty,
        content: content(file)?,
        position: file.position.clone(),
        quotes: file.quotes.iter().map(quote).collect::<CliResult<_>>()?,
        frame_independent: file.frame_independent,
        frames,
        derived: file.derived,
        derived_from: file
            .derived_from
            .iter()
            .copied()
            .map(ClaimId::from_uuid)
            .collect(),
        release: file.release.unwrap_or(FactRelease::None),
    })
}

fn check_name(check: Check) -> &'static str {
    match check {
        Check::NotRun => "not_run",
        Check::Passed => "passed",
        Check::Failed => "failed",
        Check::NotApplicable => "not_applicable",
        Check::UserReleased => "user_released",
    }
}

fn checks_json(outcome: &ProposalOutcome) -> Value {
    let c = &outcome.checks;
    json!({
        "source": check_name(c.source),
        "quote": check_name(c.quote),
        "validation": check_name(c.validation),
        "duplicate": check_name(c.duplicate),
        "frame": check_name(c.frame),
    })
}

fn recorded_json(recorded: &Recorded) -> Value {
    match recorded {
        Recorded::Rejected => json!({ "kind": "rejected" }),
        Recorded::Pending => json!({ "kind": "pending" }),
        Recorded::NewClaim(id) => json!({ "kind": "new_claim", "claim": id.to_string() }),
        Recorded::AttachedSupport { to } => {
            json!({ "kind": "attached_support", "claim": to.to_string() })
        }
        Recorded::ReleasedExisting { to } => {
            json!({ "kind": "released_existing", "claim": to.to_string() })
        }
    }
}

pub fn propose_file(host: &mut Host, path: &Path) -> CliResult<Report> {
    let file = read_file(path)?;
    let input = input(host, &file)?;
    let env = host.ports.env();
    let outcome = propose(&mut host.conn, &env, &Actor::User, input)?;
    let checks = checks_json(&outcome);
    let mut text = vec![format!(
        "proposal {}: {}",
        outcome.proposal_id,
        outcome.stage.as_str()
    )];
    if let Some(object) = checks.as_object() {
        let parts: Vec<String> = object
            .iter()
            .map(|(check, state)| format!("{check} {}", state.as_str().unwrap_or_default()))
            .collect();
        text.push(format!("checks: {}", parts.join(", ")));
    }
    if let Some(reason) = &outcome.rejection {
        text.push(format!("rejected: {reason}"));
    }
    if let Some(reason) = &outcome.not_integrated {
        text.push(format!("not integrated: {reason}"));
    }
    let claim = match outcome.recorded {
        Recorded::NewClaim(id) | Recorded::AttachedSupport { to: id } => {
            Some(where_from(&host.conn, &env, &Actor::User, id)?)
        }
        _ => None,
    };
    if let Some(view) = &claim {
        text.push(String::new());
        text.push(claim_text(view));
    }
    Ok(Report {
        text: text.join("\n"),
        json: json!({
            "proposal": outcome.proposal_id.to_string(),
            "stage": outcome.stage.as_str(),
            "checks": checks,
            "rejection": outcome.rejection,
            "not_integrated": outcome.not_integrated,
            "recorded": recorded_json(&outcome.recorded),
            "quotes": outcome.quotes.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "claim": claim.as_ref().map(claim_json),
        }),
        code: if outcome.rejection.is_some() { 1 } else { 0 },
    })
}
