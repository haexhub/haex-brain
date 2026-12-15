//! Code repositories (FR-051, FR-053). The exact commit id is the version of a repository
//! source, and a quote names one file of it: [`archive_repository_file`] reads only that file at
//! that commit through `FetchPort` and refuses any revision that is not a full commit id, so a
//! quote can always be located in the precise state of the file it was taken from. The tree is
//! never read as a whole and nothing of it is stored, since the repository can be fetched again
//! at that commit.
//!
//! The native reader ([`file_at_revision`], [`revisions`]) opens a local repository with
//! pure-Rust `gix` (no git binary).

use std::path::Path;

use brain_core::error::PortError;
use brain_core::ids::{is_exact_commit_id, RepositoryPath};
use brain_core::ports::{FetchMetadata, Fetched, PortResult};
use gix::objs::tree::EntryKind;

use crate::archive::{Archiver, Reading, SourceFetch, SourceRef, SourcesError, SourcesResult};
use crate::web::PLAIN_TEXT_EXTRACTOR_VERSION;

/// Reads `path` of the repository at `revision`, an exact commit id, through the archiver's
/// ports. The text of the file is its bytes decoded as UTF-8.
pub fn archive_repository_file(
    archiver: &Archiver<'_>,
    source: &SourceRef<'_>,
    revision: &str,
    path: &RepositoryPath,
) -> SourcesResult<SourceFetch> {
    if !is_exact_commit_id(revision) {
        return Err(SourcesError::NotExactRevision {
            locator: source.locator.to_owned(),
            found: Some(revision.to_owned()),
        });
    }
    let retrieved = archiver.fetch_file_permitted(source.locator, revision, path)?;
    let found = &retrieved.fetched.metadata.revision;
    if found.as_deref() != Some(revision) {
        return Err(SourcesError::OtherRevision {
            locator: source.locator.to_owned(),
            asked: revision.to_owned(),
            found: found.clone(),
        });
    }
    let reading = Reading {
        text: String::from_utf8_lossy(&retrieved.fetched.bytes).into_owned(),
        extractor_version: PLAIN_TEXT_EXTRACTOR_VERSION.to_owned(),
        path: Some(path.clone()),
        page_starts: None,
    };
    archiver.store(source, retrieved, reading)
}

fn failed(detail: impl std::fmt::Display) -> PortError {
    PortError::Failed {
        port: "FetchPort",
        detail: format!("repository: {detail}"),
    }
}

fn open(repository: &Path) -> PortResult<gix::Repository> {
    gix::open(repository).map_err(|error| failed(format!("{}: {error}", repository.display())))
}

/// The bytes of one file of a local repository at an exact commit, at most `max_bytes` of them.
/// `locator` is recorded as where they were retrieved from, the commit id as their revision.
pub fn file_at_revision(
    repository: &Path,
    locator: &str,
    revision: &str,
    path: &RepositoryPath,
    max_bytes: u64,
) -> PortResult<Fetched> {
    let id = exact_commit(revision)?;
    read_file(&open(repository)?, id, locator, path, max_bytes)
}

fn exact_commit(revision: &str) -> PortResult<gix::ObjectId> {
    if !is_exact_commit_id(revision) {
        return Err(failed(format!("{revision} is not an exact commit id")));
    }
    gix::ObjectId::from_hex(revision.as_bytes()).map_err(failed)
}

fn read_file(
    repo: &gix::Repository,
    id: gix::ObjectId,
    locator: &str,
    path: &RepositoryPath,
    max_bytes: u64,
) -> PortResult<Fetched> {
    let revision = id.to_string();
    let commit = repo.find_commit(id).map_err(failed)?;
    let tree = commit.tree().map_err(failed)?;
    let what = || format!("{locator} at {revision}: {}", path.as_str());
    let entry = tree
        .lookup_entry(path.as_str().split('/'))
        .map_err(failed)?
        .ok_or_else(|| PortError::NotFound {
            port: "FetchPort",
            what: what(),
        })?;
    if !matches!(
        entry.mode().kind(),
        EntryKind::Blob | EntryKind::BlobExecutable
    ) {
        return Err(failed(format!("{} is not a file", what())));
    }
    let size = repo.find_header(entry.object_id()).map_err(failed)?.size();
    if size > max_bytes {
        return Err(failed(format!(
            "{} is larger than the limit of {max_bytes} bytes",
            what()
        )));
    }
    let bytes = repo
        .find_object(entry.object_id())
        .map_err(failed)?
        .detach()
        .data;
    Ok(Fetched {
        bytes,
        metadata: FetchMetadata {
            retrieved_from: locator.to_owned(),
            content_type: None,
            revision: Some(commit.id().to_string()),
        },
    })
}

/// Full commit ids reachable from `HEAD`, `HEAD` first.
pub fn revisions(repository: &Path) -> PortResult<Vec<String>> {
    let repo = open(repository)?;
    let head = repo.head_id().map_err(failed)?;
    let ids = head
        .ancestors()
        .all()
        .map_err(failed)?
        .map(|info| info.map(|info| info.id.to_string()).map_err(failed))
        .collect();
    ids
}
