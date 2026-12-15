//! The source edge (FR-006, FR-007, FR-096): a fetch yields the source fingerprint of its
//! version, the text extracted from it and that text's extraction fingerprint. The text is
//! returned to the caller in memory, for the quote check and the excerpt of this intake or
//! re-check, and is kept nowhere. Only when the user asked for a full copy of the source does
//! `BlobPort` store the original bytes and the extracted text where it differs from them.
//!
//! A version's id is derived by `brain-core` from the source and its archive hash: the sha256
//! of the original bytes, or for a repository the hash of its locator and exact commit. A
//! re-fetch with another hash is a new version; an equal one is the version that exists and
//! still yields its text, so a re-check can verify against it (FR-097).
//!
//! Every fetch goes through [`Archiver::fetch_permitted`] or [`Archiver::fetch_file_permitted`],
//! which ask the permit port before any other port (FR-028). Time comes from `ClockPort`; this
//! module touches no file and no clock itself, and nothing here writes to a database.

use brain_core::error::{PortError, ValidationError};
use brain_core::ids::{
    BlobId, ExtractionFingerprint, RepositoryPath, SourceExtractionId, SourceId, SourceVersionId,
};
use brain_core::ports::{
    BlobPort, ClockPort, FetchPort, Fetched, PermitPort, PortResult, Timestamp,
};
use brain_core::quote::{extraction_fingerprint, ExtractedText};
use thiserror::Error;

use crate::permit::ensure_permitted;

#[cfg(test)]
#[path = "archive_tests.rs"]
mod archive_tests;

/// Why a source could not be fetched or fingerprinted.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SourcesError {
    #[error(transparent)]
    Port(#[from] PortError),
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// A PDF without usable text is refused as a source (FR-052).
    #[error("no usable text in the PDF {locator}")]
    NoUsableText { locator: String },
    /// A repository version needs its exact commit id (FR-053).
    #[error("repository {locator} gave no exact revision identifier (got {found:?})")]
    NotExactRevision {
        locator: String,
        found: Option<String>,
    },
    /// The fetch answered with another commit than the one asked for.
    #[error("repository {locator} answered with revision {found:?} instead of {asked}")]
    OtherRevision {
        locator: String,
        asked: String,
        found: Option<String>,
    },
}

pub type SourcesResult<T> = Result<T, SourcesError>;

/// The ports a fetch uses and the device that fetches.
#[derive(Clone, Copy)]
pub struct Archiver<'a> {
    pub permit: &'a dyn PermitPort,
    pub fetch: &'a dyn FetchPort,
    /// Used only for a full copy the user asked for.
    pub blobs: &'a dyn BlobPort,
    pub clock: &'a dyn ClockPort,
    /// Label of the fetching device; provenance, not current presence (FR-093).
    pub device: &'a str,
}

/// The source to fetch, the versions it already has and whether its full copy is kept.
#[derive(Debug, Clone, Copy)]
pub struct SourceRef<'a> {
    pub id: SourceId,
    pub locator: &'a str,
    /// An identical re-fetch matches one of these and yields no new version.
    pub known_versions: &'a [SourceVersionId],
    /// The user asked to keep a full copy of this source (FR-096).
    pub keep_full_copy: bool,
}

/// A file stored through `BlobPort`: the hash of its bytes and their size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRef {
    pub hash: BlobId,
    pub size: u64,
}

/// The source fingerprint of a new version (FR-006): a record, not a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedVersion {
    pub id: SourceVersionId,
    pub source_id: SourceId,
    /// The sha256 of the original bytes, or of a repository's locator and commit record.
    pub archive_hash: BlobId,
    /// Size of the original bytes; a repository version names a commit and has none.
    pub byte_size: Option<u64>,
    pub retrieved_at: Timestamp,
    pub retrieved_from: String,
    /// As the fetch reported it, or the default of the source kind; none for a repository.
    pub content_type: Option<String>,
    pub acquired_on_device: String,
    /// Exact commit id of a repository (FR-053).
    pub revision: Option<String>,
    /// Pages of a PDF, where the extractor reports them (FR-052).
    pub page_count: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Archived {
    New(Box<ArchivedVersion>),
    /// The source already has this version; its earlier fingerprint stays.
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

/// One extracted text of a version (FR-006): its fingerprint and, for this fetch only, the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extraction {
    pub id: SourceExtractionId,
    /// The file of a repository the text comes from.
    pub path: Option<RepositoryPath>,
    pub fingerprint: ExtractionFingerprint,
    /// Held in memory for the quote check and the excerpt; never stored except as a full copy.
    pub text: ExtractedText,
    /// Byte offsets in the text where each PDF page starts, where the extractor reports them.
    pub page_starts: Option<Vec<usize>>,
}

/// The files of a full copy, stored through `BlobPort`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullCopyBlobs {
    pub original: BlobRef,
    /// The extracted text, unless it equals the original bytes.
    pub text: Option<BlobRef>,
}

/// What one fetch of a source yields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFetch {
    pub version: Archived,
    pub extraction: Extraction,
    /// Present only when the source's full copy is kept and the source can have one.
    pub full_copy: Option<FullCopyBlobs>,
}

/// The text a source kind read from its fetch and how it was read.
#[derive(Debug, Clone)]
pub(crate) struct Reading {
    pub text: String,
    pub extractor_version: String,
    /// The repository file the text is; a repository version names its commit, not its bytes.
    pub path: Option<RepositoryPath>,
    pub page_starts: Option<Vec<usize>>,
}

fn require_text(field: &'static str, value: &str) -> SourcesResult<()> {
    if value.trim().is_empty() {
        return Err(ValidationError::EmptyField(field).into());
    }
    Ok(())
}

/// Fetched bytes and the time they were fetched, read from the clock right after the fetch so
/// that extraction does not shift it.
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
        Ok(self.retrieved(fetched))
    }

    /// Like [`Self::fetch_permitted`], for one file of a repository at an exact commit.
    pub(crate) fn fetch_file_permitted(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
    ) -> SourcesResult<Retrieved> {
        ensure_permitted(self.permit, repository)?;
        let fetched = self
            .fetch
            .fetch_file_at_revision(repository, revision, path)?;
        Ok(self.retrieved(fetched))
    }

    fn retrieved(&self, fetched: Fetched) -> Retrieved {
        Retrieved {
            fetched,
            at: self.clock.now(),
        }
    }

    /// Fingerprints a fetch and its reading. Every value is checked before the first blob of a
    /// full copy is stored. Should a later put fail, an earlier blob may remain stored without
    /// a full copy: blobs are content-addressed and shared, so it is not deleted (another full
    /// copy may hold the same bytes) and a retry reuses it.
    pub(crate) fn store(
        &self,
        source: &SourceRef<'_>,
        retrieved: Retrieved,
        reading: Reading,
    ) -> SourcesResult<SourceFetch> {
        let Retrieved { fetched, at } = retrieved;
        require_text("acquiring device", self.device)?;
        require_text("retrieved from", &fetched.metadata.retrieved_from)?;
        let text = ExtractedText::new(reading.text);
        let fingerprint = extraction_fingerprint(&text, &reading.extractor_version)?;
        let (archive_hash, byte_size, content_type) = match &reading.path {
            Some(_) => {
                let revision = fetched.metadata.revision.as_deref().unwrap_or_default();
                let hash = BlobId::of_repository_commit(source.locator, revision)?;
                (hash, None, None)
            }
            None => {
                let size = u64::try_from(fetched.bytes.len()).expect("a length fits u64");
                let content_type = fetched.metadata.content_type.clone();
                (BlobId::of(&fetched.bytes), Some(size), content_type)
            }
        };
        let id = SourceVersionId::derive(&source.id, &archive_hash);
        let extraction = Extraction {
            id: SourceExtractionId::derive(&id, reading.path.as_ref(), &fingerprint),
            path: reading.path,
            fingerprint,
            text,
            page_starts: reading.page_starts,
        };
        // A repository version has no full copy: the commit can be fetched again (FR-053).
        let full_copy = if source.keep_full_copy && extraction.path.is_none() {
            Some(self.full_copy(&fetched.bytes, extraction.text.original())?)
        } else {
            None
        };
        let version = if source.known_versions.contains(&id) {
            Archived::Unchanged(id)
        } else {
            let page_count = extraction.page_starts.as_ref().map(Vec::len);
            Archived::New(Box::new(ArchivedVersion {
                id,
                source_id: source.id,
                archive_hash,
                byte_size,
                retrieved_at: at,
                retrieved_from: fetched.metadata.retrieved_from,
                content_type,
                acquired_on_device: self.device.to_owned(),
                revision: fetched.metadata.revision,
                page_count,
            }))
        };
        Ok(SourceFetch {
            version,
            extraction,
            full_copy,
        })
    }

    fn full_copy(&self, original: &[u8], text: &str) -> PortResult<FullCopyBlobs> {
        let original_blob = self.put(original)?;
        let text = (text.as_bytes() != original)
            .then(|| self.put(text.as_bytes()))
            .transpose()?;
        Ok(FullCopyBlobs {
            original: original_blob,
            text,
        })
    }

    /// Stores the bytes and checks that the port filed them under their own hash.
    fn put(&self, bytes: &[u8]) -> PortResult<BlobRef> {
        let expected = BlobId::of(bytes);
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
