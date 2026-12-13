//! The archiver (FR-006, FR-007): fetched bytes are hashed, stored through `BlobPort` and become
//! a source version whose id `brain-core` derives from the source and that hash. A re-fetch with
//! changed bytes is a new version; earlier versions and their bytes are never touched. Bytes that
//! a version of the source already holds are no new version and are not stored again.
//!
//! Every fetch goes through [`Archiver::fetch_permitted`], which asks the permit port before any
//! other port (FR-028). Time comes from `ClockPort`; this module touches no file and no clock
//! itself. The result is a value for the caller to persist; nothing here writes to a database.

use brain_core::error::{PortError, ValidationError};
use brain_core::ids::{BlobId, SourceId, SourceVersionId};
use brain_core::ports::{
    BlobPort, ClockPort, FetchPort, Fetched, PdfText, PermitPort, PortResult, Timestamp,
};
use thiserror::Error;

use crate::permit::ensure_permitted;

#[cfg(test)]
#[path = "archive_tests.rs"]
mod archive_tests;

/// Why a source could not be archived.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SourcesError {
    #[error(transparent)]
    Port(#[from] PortError),
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// A PDF without usable text is refused as a source (FR-052).
    #[error("no usable text in the PDF {locator}")]
    NoUsableText { locator: String },
    /// A repository version needs its exact revision identifier (FR-053).
    #[error("repository {locator} gave no exact revision identifier (got {found:?})")]
    NotExactRevision {
        locator: String,
        found: Option<String>,
    },
}

pub type SourcesResult<T> = Result<T, SourcesError>;

/// The ports an archiving run uses and the device that acquires the bytes.
#[derive(Clone, Copy)]
pub struct Archiver<'a> {
    pub permit: &'a dyn PermitPort,
    pub fetch: &'a dyn FetchPort,
    pub blobs: &'a dyn BlobPort,
    pub clock: &'a dyn ClockPort,
    /// Label of the acquiring device; provenance, not current presence (FR-093).
    pub device: &'a str,
}

/// The source to archive and the versions it already has.
#[derive(Debug, Clone, Copy)]
pub struct SourceRef<'a> {
    pub id: SourceId,
    pub locator: &'a str,
    /// An identical re-fetch matches one of these and yields no new version.
    pub known_versions: &'a [SourceVersionId],
}

/// A stored blob: the hash of its bytes and their size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRef {
    pub hash: BlobId,
    pub size: u64,
}

/// A new source version with its retrieval details, ready for the caller to persist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedVersion {
    pub id: SourceVersionId,
    pub source_id: SourceId,
    /// Hash of the archived original bytes; equals `original.hash`.
    pub archive_hash: BlobId,
    pub original: BlobRef,
    /// Extracted text where it is not the original itself (PDFs, FR-052).
    pub text: Option<BlobRef>,
    pub retrieved_at: Timestamp,
    pub retrieved_from: String,
    pub content_type: Option<String>,
    pub acquired_on_device: String,
    /// Exact revision identifier of a repository (FR-053).
    pub revision: Option<String>,
    pub extractor_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Archived {
    New(Box<ArchivedVersion>),
    /// The source already has a version with these bytes; nothing was stored.
    Unchanged(SourceVersionId),
}

impl Archived {
    pub fn id(&self) -> SourceVersionId {
        match self {
            Archived::New(version) => version.id,
            Archived::Unchanged(id) => *id,
        }
    }
}

fn require_text(field: &'static str, value: &str) -> SourcesResult<()> {
    if value.trim().is_empty() {
        return Err(ValidationError::EmptyField(field).into());
    }
    Ok(())
}

/// Fetched bytes and the time they were fetched, read from the clock right after the fetch so
/// that extraction or storage time does not shift it.
#[derive(Debug, Clone)]
pub(crate) struct Retrieved {
    pub fetched: Fetched,
    pub at: Timestamp,
}

impl Archiver<'_> {
    /// Asks the permit port, and only when the source is permitted, the fetch port.
    pub(crate) fn fetch_permitted(&self, locator: &str) -> SourcesResult<Retrieved> {
        ensure_permitted(self.permit, locator)?;
        let fetched = self.fetch.fetch(locator)?;
        Ok(Retrieved {
            fetched,
            at: self.clock.now(),
        })
    }

    /// The version the source already has with exactly these bytes, if any.
    pub(crate) fn known_version(source: &SourceRef<'_>, bytes: &[u8]) -> Option<SourceVersionId> {
        let id = SourceVersionId::derive(&source.id, &BlobId::of(bytes));
        source.known_versions.contains(&id).then_some(id)
    }

    /// Archives fetched bytes, with the extracted text where there is one. Every value is checked
    /// before the first blob is stored. Should a later put fail, an earlier blob may remain
    /// stored without a version: blobs are content-addressed and shared, so it is not deleted
    /// (another version may hold the same bytes) and a retry reuses it.
    pub(crate) fn store(
        &self,
        source: &SourceRef<'_>,
        retrieved: Retrieved,
        extracted: Option<PdfText>,
    ) -> SourcesResult<Archived> {
        let Retrieved { fetched, at } = retrieved;
        require_text("acquiring device", self.device)?;
        require_text("retrieved from", &fetched.metadata.retrieved_from)?;
        if let Some(extracted) = &extracted {
            require_text("extractor version", &extracted.extractor_version)?;
        }
        let archive_hash = BlobId::of(&fetched.bytes);
        let id = SourceVersionId::derive(&source.id, &archive_hash);
        if source.known_versions.contains(&id) {
            return Ok(Archived::Unchanged(id));
        }
        let original = self.put(&fetched.bytes, archive_hash)?;
        let (text, extractor_version) = match extracted {
            Some(extracted) => {
                let bytes = extracted.text.as_bytes();
                let text = self.put(bytes, BlobId::of(bytes))?;
                (Some(text), Some(extracted.extractor_version))
            }
            None => (None, None),
        };
        Ok(Archived::New(Box::new(ArchivedVersion {
            id,
            source_id: source.id,
            archive_hash: original.hash.clone(),
            original,
            text,
            retrieved_at: at,
            retrieved_from: fetched.metadata.retrieved_from,
            content_type: fetched.metadata.content_type,
            acquired_on_device: self.device.to_owned(),
            revision: fetched.metadata.revision,
            extractor_version,
        })))
    }

    /// Stores the bytes and checks that the port filed them under their own hash.
    fn put(&self, bytes: &[u8], expected: BlobId) -> PortResult<BlobRef> {
        let stored = self.blobs.put(bytes)?;
        if stored != expected {
            return Err(PortError::Failed {
                port: "BlobPort",
                detail: format!("stored under {stored}, expected {expected}"),
            });
        }
        let size = u64::try_from(bytes.len()).expect("a slice length fits u64");
        Ok(BlobRef {
            hash: expected,
            size,
        })
    }
}
