//! Code repositories (FR-051, FR-053). The exact revision identifier, the full commit id, is
//! the version of a repository source: [`archive_repository`] refuses a fetch that does not name
//! one, so a quote can always be located in the precise state of the files it was taken from.
//!
//! The native reader ([`snapshot`], [`revisions`]) opens a local repository with pure-Rust `gix`
//! (no git binary) and serialises the files of the `HEAD` commit into one deterministic byte
//! string, the archived bytes of the version:
//!
//! ```text
//! haex-brain repository snapshot 1\n
//! revision <full commit id>\n
//! then for every entry, in byte order of its path:
//! <kind> <path length> <data length>\n<path>\n<data>\n
//! ```
//!
//! `kind` is `file`, `exec`, `link` (data: the link target) or `submodule` (data: the commit id
//! of the submodule). The revision is part of the bytes, so every commit is its own version even
//! when its files equal those of another commit.

use std::path::Path;

use brain_core::error::PortError;
use brain_core::ports::{FetchMetadata, Fetched, PortResult};
use gix::objs::tree::EntryKind;

use crate::archive::{Archived, Archiver, SourceRef, SourcesError, SourcesResult};

/// Content type recorded for a native repository snapshot.
pub const SNAPSHOT_CONTENT_TYPE: &str = "application/vnd.haex-brain.repository-snapshot.v1";

/// A full object id in lowercase hex: 40 digits for SHA-1, 64 for SHA-256. Branch names, tags
/// and abbreviated ids are not exact: they can point elsewhere tomorrow.
fn is_exact_revision(revision: &str) -> bool {
    matches!(revision.len(), 40 | 64)
        && revision
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Fetches the repository through the archiver's ports and archives it with its exact revision.
pub fn archive_repository(
    archiver: &Archiver<'_>,
    source: &SourceRef<'_>,
) -> SourcesResult<Archived> {
    let retrieved = archiver.fetch_permitted(source.locator)?;
    match retrieved.fetched.metadata.revision.as_deref() {
        Some(revision) if is_exact_revision(revision) => archiver.store(source, retrieved, None),
        found => Err(SourcesError::NotExactRevision {
            locator: source.locator.to_owned(),
            found: found.map(str::to_owned),
        }),
    }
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

/// The files of the `HEAD` commit of a local repository as one archived byte string, with the
/// full commit id as revision. `locator` is recorded as where the bytes were retrieved from.
pub fn snapshot(repository: &Path, locator: &str, max_bytes: u64) -> PortResult<Fetched> {
    let repo = open(repository)?;
    let commit = repo.head_commit().map_err(failed)?;
    let revision = commit.id().to_string();
    let tree = commit.tree().map_err(failed)?;
    let mut recorder = gix::traverse::tree::Recorder::default();
    tree.traverse()
        .breadthfirst(&mut recorder)
        .map_err(failed)?;
    let mut records = recorder.records;
    records.sort_by(|a, b| a.filepath.cmp(&b.filepath));

    let mut bytes = format!("haex-brain repository snapshot 1\nrevision {revision}\n").into_bytes();
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(failed(format!(
            "snapshot exceeds the limit of {max_bytes} bytes"
        )));
    }
    for record in records {
        let (kind, data_len) = match record.mode.kind() {
            EntryKind::Tree => continue,
            EntryKind::Blob => ("file", repo.find_header(record.oid).map_err(failed)?.size()),
            EntryKind::BlobExecutable => {
                ("exec", repo.find_header(record.oid).map_err(failed)?.size())
            }
            EntryKind::Link => ("link", repo.find_header(record.oid).map_err(failed)?.size()),
            EntryKind::Commit => (
                "submodule",
                u64::try_from(record.oid.to_string().len()).unwrap_or(u64::MAX),
            ),
        };
        let header = format!("{kind} {} {data_len}\n", record.filepath.len());
        let current_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let path_len = u64::try_from(record.filepath.len()).unwrap_or(u64::MAX);
        let added_len = u64::try_from(header.len())
            .unwrap_or(u64::MAX)
            .saturating_add(path_len)
            .saturating_add(1)
            .saturating_add(data_len)
            .saturating_add(1);
        if current_len.saturating_add(added_len) > max_bytes {
            return Err(failed(format!(
                "snapshot exceeds the limit of {max_bytes} bytes"
            )));
        }
        let data = match record.mode.kind() {
            EntryKind::Tree => continue,
            EntryKind::Blob | EntryKind::BlobExecutable | EntryKind::Link => {
                blob(&repo, record.oid)?
            }
            EntryKind::Commit => record.oid.to_string().into_bytes(),
        };
        bytes.extend_from_slice(header.as_bytes());
        bytes.extend_from_slice(&record.filepath);
        bytes.push(b'\n');
        bytes.extend_from_slice(&data);
        bytes.push(b'\n');
    }
    Ok(Fetched {
        bytes,
        metadata: FetchMetadata {
            retrieved_from: locator.to_owned(),
            content_type: Some(SNAPSHOT_CONTENT_TYPE.to_owned()),
            revision: Some(revision),
        },
    })
}

fn blob(repo: &gix::Repository, id: gix::ObjectId) -> PortResult<Vec<u8>> {
    Ok(repo.find_object(id).map_err(failed)?.detach().data)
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
