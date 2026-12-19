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
//! `free_text` replaces `structured`; a quote from a repository adds `revision` and `path`. The
//! file is read by `brain_kb::json::proposal_input`, as the vault reads `brain_propose`.

use std::path::Path;

use brain_core::actor::Actor;
use brain_kb::json::{checks_json, proposal_input, proposal_json};
use brain_kb::propose::propose;
use brain_kb::read::where_from;
use brain_store::wiki_repo::Recorded;

use crate::error::{CliError, CliResult};
use crate::host::Host;
use crate::output::Report;
use crate::render::claim_text;

fn read_file(path: &Path) -> CliResult<serde_json::Value> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| CliError::usage(format!("cannot read {}: {error}", path.display())))?;
    toml::from_str(&text)
        .map_err(|error| CliError::usage(format!("invalid proposal {}: {error}", path.display())))
}

pub fn propose_file(host: &mut Host, path: &Path) -> CliResult<Report> {
    let file = read_file(path)?;
    let input = proposal_input(&host.conn, &Actor::User, &file)?;
    let env = host.ports.env();
    let outcome = propose(&mut host.conn, &env, &Actor::User, input)?;
    let checks = checks_json(&outcome.checks);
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
        json: proposal_json(&outcome, claim.as_ref()),
        code: if outcome.rejection.is_some() { 1 } else { 0 },
    })
}
