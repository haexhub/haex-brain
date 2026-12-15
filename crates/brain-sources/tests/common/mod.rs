//! Port fakes and builders shared by the archiver tests.

#![allow(dead_code)]

use brain_core::ids::{SourceId, SourceVersionId};
use brain_core::ports::{FetchMetadata, Fetched, Timestamp};
use brain_core::ports_fakes::{FakePdfText, FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};
use brain_sources::archive::{Archived, ArchivedVersion, Archiver, SourceFetch, SourceRef};

pub const DEVICE: &str = "laptop";

pub struct World {
    pub permit: FakePermit,
    pub fetch: ScriptedFetch,
    pub blobs: MemoryBlobs,
    pub clock: FixedClock,
    pub pdf: FakePdfText,
}

impl World {
    pub fn new() -> Self {
        Self {
            permit: FakePermit::new(),
            fetch: ScriptedFetch::new(),
            blobs: MemoryBlobs::new(),
            clock: FixedClock::new(Timestamp::from_unix_seconds(1_750_000_000)),
            pdf: FakePdfText::new(),
        }
    }

    pub fn archiver(&self) -> Archiver<'_> {
        Archiver {
            permit: &self.permit,
            fetch: &self.fetch,
            blobs: &self.blobs,
            clock: &self.clock,
            device: DEVICE,
        }
    }
}

pub fn fetched(locator: &str, bytes: &[u8], content_type: Option<&str>) -> Fetched {
    Fetched {
        bytes: bytes.to_vec(),
        metadata: FetchMetadata {
            retrieved_from: locator.to_owned(),
            content_type: content_type.map(str::to_owned),
            revision: None,
        },
    }
}

pub fn source<'a>(locator: &'a str, known: &'a [SourceVersionId]) -> SourceRef<'a> {
    SourceRef {
        id: SourceId::from_uuid(uuid::Uuid::from_bytes([3; 16])),
        locator,
        known_versions: known,
        keep_full_copy: false,
    }
}

/// The same source with its full copy requested.
pub fn kept<'a>(locator: &'a str, known: &'a [SourceVersionId]) -> SourceRef<'a> {
    SourceRef {
        keep_full_copy: true,
        ..source(locator, known)
    }
}

pub fn new_version(fetch: &SourceFetch) -> ArchivedVersion {
    match &fetch.version {
        Archived::New(version) => (**version).clone(),
        Archived::Unchanged(id) => panic!("expected a new version, got unchanged {id}"),
    }
}
