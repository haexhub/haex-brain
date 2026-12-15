//! `brain sources add|keep-full-copy|verify|rate`: fetch a permitted source and record its
//! fingerprint, keep a full copy on request (FR-096), re-check a quote by fetching its source
//! again, printing its re-check state (FR-097, FR-098), and record the user's rating of a source
//! (FR-009).

use brain_core::actor::Actor;
use brain_core::credibility::{Level, RatedBy, Rating};
use brain_core::ids::{QuoteId, SourceId};
use brain_kb::full_copy::{
    add_source_keeping_full_copy, keep_full_copy as keep, FullCopyOutcome, FullCopyResult,
};
use brain_kb::ratings::rate_source;
use brain_kb::read::quote_origin;
use brain_kb::recheck::{recheck_quote, Revalidation};
use brain_kb::sources::{add_source, FetchedSource, RepositoryFile, SourceRequest};
use brain_kb::view::QuoteView;
use brain_store::source_repo::SourceType;
use serde_json::{json, Value};

use crate::error::{CliError, CliResult, PORT};
use crate::host::Host;
use crate::output::Report;
use crate::render::{name, origin_json, origin_text, time};
use crate::wiki::parse_id;

/// The request for a locator: a web page for `http(s)://`, a PDF by its extension, a file of a
/// repository when a commit and path are given, otherwise a text file.
pub fn request(locator: &str, file: Option<RepositoryFile>) -> SourceRequest {
    let lower = locator.trim().to_lowercase();
    let ty = if file.is_some() {
        SourceType::Repository
    } else if lower.ends_with(".pdf") {
        SourceType::Pdf
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        SourceType::Web
    } else {
        SourceType::TextFile
    };
    SourceRequest {
        locator: locator.trim().to_owned(),
        ty,
        file,
    }
}

pub fn add(host: &mut Host, locator: &str, keep_full_copy: bool) -> CliResult<Report> {
    let env = host.ports.env();
    let request = request(locator, None);
    if !keep_full_copy {
        let fetched = add_source(&mut host.conn, &env, &Actor::User, &request)?;
        let (text, json) = fetched_report(&fetched);
        return Ok(Report::ok(text.join("\n"), json));
    }
    let result = add_source_keeping_full_copy(&mut host.conn, &env, &Actor::User, &request)?;
    let fetched = result
        .fetched
        .as_ref()
        .ok_or_else(|| CliError::port("the source was not fetched"))?;
    let (mut text, mut json) = fetched_report(fetched);
    let (line, copy) = full_copy_report(&result.outcome);
    text.push(line);
    json["full_copy"] = copy;
    Ok(Report::ok(text.join("\n"), json))
}

/// Keeps a full copy of a stored source; exit code 3 when the source could not be fetched.
pub fn keep_full_copy(host: &mut Host, source: &str) -> CliResult<Report> {
    let id = SourceId::from_uuid(parse_id(source)?);
    let FullCopyResult {
        source, outcome, ..
    } = keep(&mut host.conn, &host.ports.env(), &Actor::User, id)?;
    let (line, copy) = full_copy_report(&outcome);
    let code = match outcome {
        FullCopyOutcome::NotMade { .. } => PORT,
        _ => 0,
    };
    Ok(Report {
        text: format!(
            "source {} ({}): {}\n{line}",
            source.id,
            name(&source.ty),
            source.locator
        ),
        json: json!({
            "source": {
                "id": source.id.to_string(),
                "locator": source.locator,
                "keep_full_copy": source.keep_full_copy,
            },
            "full_copy": copy,
        }),
        code,
    })
}

/// Fetches the quote's source again and prints the re-check state; exit code 1 unless the quote
/// counts as verified.
pub fn verify(host: &mut Host, quote: &str) -> CliResult<Report> {
    let id = QuoteId::from_uuid(parse_id(quote)?);
    let env = host.ports.env();
    if let QuoteView::Removed(marker) = quote_origin(&host.conn, &env, &Actor::User, id)? {
        return Ok(Report {
            text: format!("quote {id} was removed on {}", time(marker.removed_at)),
            json: json!({ "removed": { "id": marker.id, "kind": marker.kind } }),
            code: 1,
        });
    }
    if let Revalidation::NotPermitted { locator } =
        recheck_quote(&mut host.conn, &env, &Actor::User, id)?
    {
        return Err(CliError::port(format!(
            "the source {locator} is not permitted"
        )));
    }
    Ok(match quote_origin(&host.conn, &env, &Actor::User, id)? {
        QuoteView::Present(origin) => Report {
            text: origin_text(&origin),
            json: origin_json(&origin),
            code: if origin.recheck.is_verified() { 0 } else { 1 },
        },
        QuoteView::Removed(marker) => Report {
            text: format!("quote {id} was removed on {}", time(marker.removed_at)),
            json: json!({ "removed": { "id": marker.id, "kind": marker.kind } }),
            code: 1,
        },
    })
}

/// Records the user's rating of a source and prints it with the whole rating history.
pub fn rate(host: &Host, source: &str, level: Level, reason: &str) -> CliResult<Report> {
    let id = SourceId::from_uuid(parse_id(source)?);
    let env = host.ports.env();
    let rated = rate_source(
        &host.conn,
        &env,
        &Actor::User,
        id,
        level,
        &[reason.to_owned()],
    )?;
    let mut text = vec![format!(
        "source {id} {}",
        rating_line(&rated.rating, "rated ")
    )];
    text.push(format!(
        "rating history, oldest first ({}):",
        rated.history.len()
    ));
    text.extend(
        rated
            .history
            .iter()
            .map(|r| format!("  {}", rating_line(r, ""))),
    );
    let history: Vec<Value> = rated.history.iter().map(rating_json).collect();
    Ok(Report::ok(
        text.join("\n"),
        json!({
            "source": id.to_string(),
            "rating": rating_json(&rated.rating),
            "history": history,
        }),
    ))
}

fn set_by(rating: &Rating) -> String {
    match &rating.set_by {
        RatedBy::User => "the user".into(),
        RatedBy::Rule(rule) => format!("rule {rule}"),
    }
}

fn rating_line(rating: &Rating, verb: &str) -> String {
    format!(
        "{verb}{} by {} on {}: {}",
        rating.level.label(),
        set_by(rating),
        time(rating.at),
        rating.reasons.join("; ")
    )
}

fn rating_json(rating: &Rating) -> Value {
    let (set_by, rule_id) = match &rating.set_by {
        RatedBy::User => ("user", None),
        RatedBy::Rule(rule) => ("rule", Some(rule.as_str())),
    };
    json!({
        "level": rating.level.label(),
        "set_by": set_by,
        "rule_id": rule_id,
        "reasons": rating.reasons,
        "at": time(rating.at),
    })
}

/// The lines and JSON of a fetched source: its fingerprint and retrieval details.
fn fetched_report(fetched: &FetchedSource) -> (Vec<String>, Value) {
    let (source, version) = (&fetched.source, &fetched.version);
    let fingerprint = &fetched.extraction.fingerprint;
    let state = if fetched.new_version {
        "new version"
    } else {
        "known version"
    };
    let text = vec![
        format!(
            "source {} ({}): {}",
            source.id,
            name(&source.ty),
            source.locator
        ),
        format!(
            "{state} {}: original hash {}, size {} bytes, content type {}",
            version.id,
            version.archive_hash,
            version
                .byte_size
                .map_or("unknown".into(), |s| s.to_string()),
            version.content_type.as_deref().unwrap_or("unknown")
        ),
        format!(
            "retrieved {} from {}",
            time(version.retrieved_at),
            version.retrieved_from
        ),
        format!("text hash {}", fingerprint.text_hash()),
    ];
    let json = json!({
        "source": {
            "id": source.id.to_string(),
            "locator": source.locator,
            "type": name(&source.ty),
            "new": fetched.new_source,
            "keep_full_copy": source.keep_full_copy,
        },
        "version": {
            "id": version.id.to_string(),
            "new": fetched.new_version,
            "original_hash": version.archive_hash.to_string(),
            "byte_size": version.byte_size,
            "content_type": version.content_type,
            "retrieved_at": time(version.retrieved_at),
            "retrieved_from": version.retrieved_from,
        },
        "extraction": {
            "id": fetched.extraction.id.to_string(),
            "text_hash": fingerprint.text_hash().to_string(),
        },
    });
    (text, json)
}

/// What a full-copy request did, as a line and as JSON (FR-096).
fn full_copy_report(outcome: &FullCopyOutcome) -> (String, Value) {
    match outcome {
        FullCopyOutcome::Kept { version, original } => (
            format!("full copy {original} kept for version {version}"),
            json!({
                "made": true,
                "version": version.to_string(),
                "original_hash": original.to_string(),
            }),
        ),
        FullCopyOutcome::KeptForNewVersion {
            version,
            original,
            earlier,
        } => (
            format!(
                "full copy {original} kept for the new version {version}; the earlier version \
                 {earlier} could not receive one"
            ),
            json!({
                "made": true,
                "version": version.to_string(),
                "original_hash": original.to_string(),
                "earlier_version": earlier.to_string(),
            }),
        ),
        FullCopyOutcome::NotMade { reason } => (
            format!("no full copy was made: {reason}"),
            json!({ "made": false, "reason": reason }),
        ),
    }
}
