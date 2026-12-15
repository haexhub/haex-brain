//! Ports: what the crates need from the program that embeds them (contracts/host-ports.md).
//!
//! The traits are synchronous and free of any host type. Every call returns the whole result or
//! a [`PortError`], never a partial value, so a failed call cannot produce a partial claim.
//! `ModelPort` is not here: it is defined and used by `brain-run` only.

#[cfg(test)]
#[path = "ports_tests.rs"]
mod ports_tests;

use crate::actor::Actor;
use crate::error::PortError;
use crate::ids::{BlobId, RepositoryPath};

pub type PortResult<T> = Result<T, PortError>;

/// An instant as whole seconds since the Unix epoch (UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    pub fn from_unix_seconds(seconds: i64) -> Self {
        Self(seconds)
    }

    pub fn unix_seconds(&self) -> i64 {
        self.0
    }

    /// Whole days from `earlier` to `self`, rounded down; negative when `earlier` is later.
    pub fn days_since(&self, earlier: Timestamp) -> i64 {
        let seconds = i128::from(self.0) - i128::from(earlier.0);
        i64::try_from(seconds.div_euclid(86_400)).expect("day count from i64 timestamps fits i64")
    }
}

/// Current time.
pub trait ClockPort {
    fn now(&self) -> Timestamp;
}

/// Content-addressed files of full copies, local to the device (FR-096). Only a full copy the
/// user asked for is written here: fetched bytes and extracted text otherwise stay in memory for
/// the intake or re-check that fetched them and are discarded afterwards (FR-006).
pub trait BlobPort {
    /// Stores the bytes and returns their sha256; the same bytes give the same id.
    fn put(&self, bytes: &[u8]) -> PortResult<BlobId>;
    fn get(&self, id: &BlobId) -> PortResult<Vec<u8>>;
    fn exists(&self, id: &BlobId) -> PortResult<bool>;
    fn delete(&self, id: &BlobId) -> PortResult<()>;
}

/// Text of a PDF together with the version of the extractor that produced it and, where the
/// extractor reports them, its page boundaries (FR-052).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfText {
    pub text: String,
    pub extractor_version: String,
    /// Byte offset in `text` where each page starts, page 1 first; `None` when the extractor
    /// reports no pages. A page without text starts where the next one does.
    pub page_starts: Option<Vec<usize>>,
}

impl PdfText {
    /// The number of pages, where known.
    pub fn page_count(&self) -> Option<usize> {
        self.page_starts.as_ref().map(Vec::len)
    }

    /// The page, counted from 1, that holds the byte at `offset` of the text; `None` when pages
    /// are not known or the offset lies past the text. Meaningful only for boundaries that pass
    /// [`Self::check_pages`].
    pub fn page_of(&self, offset: usize) -> Option<usize> {
        let starts = self.page_starts.as_ref()?;
        if offset >= self.text.len() || starts.is_empty() {
            return None;
        }
        Some(starts.partition_point(|start| *start <= offset).max(1))
    }

    /// Reported page boundaries start at 0, never go back and lie on character boundaries of
    /// the text. A host that reports other boundaries has made an error, not a document.
    pub fn check_pages(&self) -> PortResult<()> {
        let Some(starts) = &self.page_starts else {
            return Ok(());
        };
        let valid = starts.first() == Some(&0)
            && starts.windows(2).all(|pair| pair[0] <= pair[1])
            && starts
                .iter()
                .all(|start| self.text.is_char_boundary(*start));
        if valid {
            Ok(())
        } else {
            Err(PortError::Failed {
                port: "PdfTextPort",
                detail: "page boundaries must start at 0, rise and lie on the text".into(),
            })
        }
    }
}

pub trait PdfTextPort {
    fn extract(&self, bytes: &[u8]) -> PortResult<PdfText>;
}

/// Retrieval details of a fetch. `revision` carries the exact revision of a repository (FR-053).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchMetadata {
    pub retrieved_from: String,
    pub content_type: Option<String>,
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub bytes: Vec<u8>,
    pub metadata: FetchMetadata,
}

/// Retrieves a web page, a file, or a file of a repository at an exact revision. Permission is
/// checked by the caller through [`PermitPort`] before any call.
pub trait FetchPort {
    fn fetch(&self, locator: &str) -> PortResult<Fetched>;
    fn list_revisions(&self, locator: &str) -> PortResult<Vec<String>>;

    /// The bytes of one file of `repository` at `revision`, an exact commit id (FR-053); the
    /// metadata names that revision. Nothing else of the tree is read. A host that cannot read
    /// single files refuses with [`PortError::Failed`], never with other content.
    fn fetch_file_at_revision(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
    ) -> PortResult<Fetched> {
        let _ = (repository, revision, path);
        Err(PortError::Failed {
            port: "FetchPort",
            detail: "this host cannot read a repository file at a revision".into(),
        })
    }
}

/// Whether a source is permitted for this project (FR-028).
pub trait PermitPort {
    fn is_permitted(&self, locator: &str) -> PortResult<bool>;
}

/// Who is calling and what they may do (FR-090, FR-091).
pub trait ActorPort {
    fn resolve(&self, caller: &str) -> PortResult<Actor>;
}
