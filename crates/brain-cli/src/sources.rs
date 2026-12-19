//! `brain sources add|keep-full-copy|verify|rate`: fetch a permitted source and record its
//! fingerprint, keep a full copy on request (FR-096), re-check a quote by fetching its source
//! again, printing its re-check state (FR-097, FR-098), and record the user's rating of a source
//! (FR-009).

use brain_core::actor::Actor;
use brain_core::credibility::{Level, RatedBy, Rating};
use brain_core::ids::{QuoteId, SourceId};
use brain_kb::full_copy::{add_source_keeping_full_copy, keep_full_copy as keep, FullCopyOutcome};
use brain_kb::json::{
    fetched_json, full_copy_json, keep_full_copy_json, name, recheck_json, source_rating_json, time,
};
use brain_kb::ratings::rate_source;
use brain_kb::read::quote_origin;
use brain_kb::recheck::{recheck_quote, Revalidation};
use brain_kb::sources::{add_source, FetchedSource, RepositoryFile, SourceRequest};
use brain_kb::view::QuoteView;
use brain_store::source_repo::SourceType;

use crate::error::{CliError, CliResult, PORT};
use crate::host::Host;
use crate::output::Report;
use crate::render::origin_text;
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
        return Ok(Report::ok(
            fetched_text(&fetched).join("\n"),
            fetched_json(&fetched),
        ));
    }
    let result = add_source_keeping_full_copy(&mut host.conn, &env, &Actor::User, &request)?;
    let fetched = result
        .fetched
        .as_ref()
        .ok_or_else(|| CliError::port("the source was not fetched"))?;
    let mut text = fetched_text(fetched);
    text.push(full_copy_line(&result.outcome));
    let mut json = fetched_json(fetched);
    json["full_copy"] = full_copy_json(&result.outcome);
    Ok(Report::ok(text.join("\n"), json))
}

/// Keeps a full copy of a stored source; exit code 3 when the source could not be fetched.
pub fn keep_full_copy(host: &mut Host, source: &str) -> CliResult<Report> {
    let id = SourceId::from_uuid(parse_id(source)?);
    let result = keep(&mut host.conn, &host.ports.env(), &Actor::User, id)?;
    let source = &result.source;
    let code = match result.outcome {
        FullCopyOutcome::NotMade { .. } => PORT,
        _ => 0,
    };
    Ok(Report {
        text: format!(
            "source {} ({}): {}\n{}",
            source.id,
            name(&source.ty),
            source.locator,
            full_copy_line(&result.outcome)
        ),
        json: keep_full_copy_json(&result),
        code,
    })
}

/// Fetches the quote's source again and prints the re-check state; exit code 1 unless the quote
/// counts as verified.
pub fn verify(host: &mut Host, quote: &str) -> CliResult<Report> {
    let id = QuoteId::from_uuid(parse_id(quote)?);
    let env = host.ports.env();
    let before = quote_origin(&host.conn, &env, &Actor::User, id)?;
    if let QuoteView::Removed(_) = before {
        return Ok(recheck_report(id, &before));
    }
    if let Revalidation::NotPermitted { locator } =
        recheck_quote(&mut host.conn, &env, &Actor::User, id)?
    {
        return Err(CliError::port(format!(
            "the source {locator} is not permitted"
        )));
    }
    Ok(recheck_report(
        id,
        &quote_origin(&host.conn, &env, &Actor::User, id)?,
    ))
}

/// The re-check state of a quote, or that it was removed; exit code 1 unless it counts as
/// verified.
fn recheck_report(id: QuoteId, view: &QuoteView) -> Report {
    let (text, code) = match view {
        QuoteView::Present(origin) => (
            origin_text(origin),
            if origin.recheck.is_verified() { 0 } else { 1 },
        ),
        QuoteView::Removed(marker) => (
            format!("quote {id} was removed on {}", time(marker.removed_at)),
            1,
        ),
    };
    Report {
        text,
        json: recheck_json(view),
        code,
    }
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
    Ok(Report::ok(text.join("\n"), source_rating_json(id, &rated)))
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

/// The lines of a fetched source: its fingerprint and retrieval details.
fn fetched_text(fetched: &FetchedSource) -> Vec<String> {
    let (source, version) = (&fetched.source, &fetched.version);
    let fingerprint = &fetched.extraction.fingerprint;
    let state = if fetched.new_version {
        "new version"
    } else {
        "known version"
    };
    vec![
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
    ]
}

/// What a full-copy request did, as a line (FR-096).
fn full_copy_line(outcome: &FullCopyOutcome) -> String {
    match outcome {
        FullCopyOutcome::Kept { version, original } => {
            format!("full copy {original} kept for version {version}")
        }
        FullCopyOutcome::KeptForNewVersion {
            version,
            original,
            earlier,
        } => format!(
            "full copy {original} kept for the new version {version}; the earlier version \
             {earlier} could not receive one"
        ),
        FullCopyOutcome::NotMade { reason } => format!("no full copy was made: {reason}"),
    }
}
