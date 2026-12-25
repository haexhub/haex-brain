//! Web pages and local text files (FR-051, FR-099). The quote check and the excerpt read their
//! text, never the raw bytes: an HTML page (content type `text/html` or
//! `application/xhtml+xml`, or a page that states none) through [`crate::html`], any other
//! text as decoded. Bytes are decoded as UTF-8; a byte that is not becomes the replacement
//! character, so the text and its hash stay deterministic. The content type is recorded as the
//! fetch reported it; a text file without one is recorded as `text/plain`, a page without one
//! as not stated. Neither has a revision, and the raw bytes are kept only as a full copy.

use brain_core::error::ValidationError;

use crate::archive::{Archiver, Reading, SourceFetch, SourceRef, SourcesResult};
use crate::html::{html_to_text, xhtml_to_text, HTML_EXTRACTOR_VERSION};

/// Recorded with the fingerprint of text that is read as decoded: text files, pages that are
/// not HTML and repository files.
pub const PLAIN_TEXT_EXTRACTOR_VERSION: &str = "plain-text/1 (utf-8)";

/// Whether the locator is an `http` or `https` address.
pub(crate) fn is_web_address(locator: &str) -> bool {
    locator
        .trim()
        .split_once("://")
        .is_some_and(|(scheme, _)| matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https"))
}

pub fn archive_web_page(
    archiver: &Archiver<'_>,
    source: &SourceRef<'_>,
) -> SourcesResult<SourceFetch> {
    if !is_web_address(source.locator) {
        return Err(not_a("web page", "an http or https address").into());
    }
    archive(archiver, source, None, false)
}

pub fn archive_text_file(
    archiver: &Archiver<'_>,
    source: &SourceRef<'_>,
) -> SourcesResult<SourceFetch> {
    if is_web_address(source.locator) {
        return Err(not_a("text file", "a local path, not a web address").into());
    }
    archive(archiver, source, Some("text/plain"), true)
}

fn not_a(what: &str, expected: &str) -> ValidationError {
    ValidationError::InvalidValue {
        field: "locator",
        reason: format!("a {what} needs {expected}"),
    }
}

fn archive(
    archiver: &Archiver<'_>,
    source: &SourceRef<'_>,
    default_content_type: Option<&str>,
    reject_repository: bool,
) -> SourcesResult<SourceFetch> {
    let mut retrieved = archiver.fetch_permitted(source.locator)?;
    let metadata = &mut retrieved.fetched.metadata;
    if reject_repository && metadata.revision.is_some() {
        return Err(not_a("text file", "a local file, not a repository directory").into());
    }
    if metadata.content_type.is_none() {
        metadata.content_type = default_content_type.map(str::to_owned);
    }
    metadata.revision = None;
    let content_type = metadata.content_type.as_deref();
    let html = is_html(content_type);
    let xhtml = is_xhtml(content_type);
    let decoded = String::from_utf8_lossy(&retrieved.fetched.bytes);
    let (text, extractor_version) = if xhtml {
        (xhtml_to_text(&decoded), "xhtml-text/3 (html5ever 0.39)")
    } else if html {
        (html_to_text(&decoded), HTML_EXTRACTOR_VERSION)
    } else {
        (decoded.into_owned(), PLAIN_TEXT_EXTRACTOR_VERSION)
    };
    let reading = Reading {
        text,
        extractor_version: extractor_version.to_owned(),
        path: None,
        page_starts: None,
    };
    archiver.store(source, retrieved, reading)
}

/// Whether the content type names HTML; a page that states no type is read as HTML.
fn is_html(content_type: Option<&str>) -> bool {
    content_type.is_none_or(|content_type| {
        let essence = content_type.split(';').next().unwrap_or_default().trim();
        essence.eq_ignore_ascii_case("text/html")
            || essence.eq_ignore_ascii_case("application/xhtml+xml")
    })
}

fn is_xhtml(content_type: Option<&str>) -> bool {
    content_type.is_some_and(|content_type| {
        content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .eq_ignore_ascii_case("application/xhtml+xml")
    })
}
