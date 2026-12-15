//! `brain sources add|verify`: fetch a permitted source and record its fingerprint, and show the
//! re-check state of a quote as recorded. Fetching again on `verify` (FR-097) and the full-copy
//! option come with T063j.

use brain_core::actor::Actor;
use brain_core::ids::QuoteId;
use brain_kb::read::quote_origin;
use brain_kb::sources::{add_source, RepositoryFile, SourceRequest};
use brain_kb::view::QuoteView;
use brain_store::source_repo::SourceType;
use serde_json::json;

use crate::error::CliResult;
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

pub fn add(host: &mut Host, locator: &str) -> CliResult<Report> {
    let env = host.ports.env();
    let fetched = add_source(&mut host.conn, &env, &Actor::User, &request(locator, None))?;
    let (source, version) = (&fetched.source, &fetched.version);
    let fingerprint = &fetched.extraction.fingerprint;
    let state = if fetched.new_version {
        "new version"
    } else {
        "known version"
    };
    let text = [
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
    Ok(Report::ok(text.join("\n"), json))
}

/// The recorded re-check state of a quote; exit code 1 unless it counts as verified.
pub fn verify(host: &Host, quote: &str) -> CliResult<Report> {
    let id = QuoteId::from_uuid(parse_id(quote)?);
    let view = quote_origin(&host.conn, &host.ports.env(), &Actor::User, id)?;
    Ok(match view {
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
