//! Web pages and local text files (FR-051). Both are archived as the bytes their fetch returned:
//! a page's HTML stays HTML, nothing is rendered or stripped. Their content type is recorded as
//! the fetch reported it; a text file without one is recorded as `text/plain`, a page without one
//! as not stated. Neither has a revision.

use brain_core::error::ValidationError;

use crate::archive::{Archived, Archiver, SourceRef, SourcesResult};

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
) -> SourcesResult<Archived> {
    if !is_web_address(source.locator) {
        return Err(not_a("web page", "an http or https address").into());
    }
    archive(archiver, source, None, false)
}

pub fn archive_text_file(
    archiver: &Archiver<'_>,
    source: &SourceRef<'_>,
) -> SourcesResult<Archived> {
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
) -> SourcesResult<Archived> {
    let mut retrieved = archiver.fetch_permitted(source.locator)?;
    let metadata = &mut retrieved.fetched.metadata;
    if reject_repository && metadata.revision.is_some() {
        return Err(not_a("text file", "a local file, not a repository directory").into());
    }
    if metadata.content_type.is_none() {
        metadata.content_type = default_content_type.map(str::to_owned);
    }
    metadata.revision = None;
    archiver.store(source, retrieved, None)
}
