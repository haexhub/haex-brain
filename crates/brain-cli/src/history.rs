//! `brain history remove <id> --reason <text>`: the permanent removal of FR-061, an explicit
//! owner action. The id names a source version or an earlier claim revision; the removal runs
//! only after the user typed `remove` or passed `--yes`.

use std::io::{BufRead, Write};

use brain_core::actor::Actor;
use brain_core::ids::SourceVersionId;
use brain_kb::json::time;
use brain_store::history_removal::{
    removal_marker, remove_permanently, OwnerRemoval, RemovalTarget,
};
use brain_store::{source_repo, StoreError};
use serde_json::json;

use crate::error::{CliError, CliResult};
use crate::host::Host;
use crate::output::Report;
use crate::wiki::parse_id;

#[cfg(test)]
#[path = "history_tests.rs"]
mod history_tests;

/// The word that confirms a removal.
pub const CONFIRMATION: &str = "remove";

fn target(host: &Host, id: uuid::Uuid) -> CliResult<RemovalTarget> {
    if let Some(marker) = removal_marker(&host.conn, &id.to_string())? {
        return Err(CliError::failed(format!(
            "{} {id} was removed on {}",
            marker.kind,
            time(marker.removed_at)
        )));
    }
    let version = SourceVersionId::from_uuid(id);
    match source_repo::source_version(&host.conn, version) {
        Ok(_) => Ok(RemovalTarget::SourceVersion(version)),
        Err(StoreError::NotFound { .. }) => Ok(RemovalTarget::ClaimRevision(id)),
        Err(error) => Err(error.into()),
    }
}

fn describe(target: RemovalTarget) -> String {
    match target {
        RemovalTarget::SourceVersion(id) => format!("source version {id}"),
        RemovalTarget::ClaimRevision(id) => format!("claim revision {id}"),
    }
}

/// Asks on `prompt` and reads the answer from `answer`; only the confirmation word agrees.
fn confirmed(what: &str, prompt: &mut dyn Write, answer: &mut dyn BufRead) -> CliResult<bool> {
    let io = |error: std::io::Error| CliError::port(format!("terminal: {error}"));
    write!(
        prompt,
        "Permanently remove {what} and everything that depends on it? This cannot be undone. \
         Type '{CONFIRMATION}' to confirm: "
    )
    .map_err(io)?;
    prompt.flush().map_err(io)?;
    let mut line = String::new();
    answer.read_line(&mut line).map_err(io)?;
    Ok(line.trim() == CONFIRMATION)
}

pub fn remove(
    host: &mut Host,
    id: &str,
    reason: &str,
    yes: bool,
    prompt: &mut dyn Write,
    answer: &mut dyn BufRead,
) -> CliResult<Report> {
    if reason.trim().is_empty() {
        return Err(CliError::usage("a removal needs a reason"));
    }
    let target = target(host, parse_id(id)?)?;
    let what = describe(target);
    if !yes && !confirmed(&what, prompt, answer)? {
        return Err(CliError::failed(format!(
            "{what} was not removed: not confirmed"
        )));
    }
    let env = host.ports.env();
    let request = OwnerRemoval {
        actor: &Actor::User,
        reason,
        at: env.clock.now(),
    };
    let outcome = remove_permanently(&mut host.conn, env.blobs, env.device, &request, target)?;
    let mut text = vec![format!("removed {what}")];
    text.extend(
        outcome
            .removed
            .iter()
            .map(|marker| format!("  {} {}", marker.kind, marker.id)),
    );
    for (hash, error) in &outcome.files.failed {
        text.push(format!(
            "  file {hash} could not be deleted yet ({error}); retried at the next start"
        ));
    }
    Ok(Report::ok(
        text.join("\n"),
        json!({
            "removed": outcome.removed.iter().map(|m| json!({
                "id": m.id,
                "kind": m.kind,
                "removed_at": time(m.removed_at),
                "reason": m.reason,
            })).collect::<Vec<_>>(),
            "files": {
                "deleted": outcome.files.deleted.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "failed": outcome.files.failed.iter().map(|(h, _)| h.to_string()).collect::<Vec<_>>(),
            },
        }),
    ))
}
