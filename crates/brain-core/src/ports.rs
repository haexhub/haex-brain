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
use crate::ids::BlobId;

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

/// Content-addressed files of archived sources, local to the device.
pub trait BlobPort {
    /// Stores the bytes and returns their sha256; the same bytes give the same id.
    fn put(&self, bytes: &[u8]) -> PortResult<BlobId>;
    fn get(&self, id: &BlobId) -> PortResult<Vec<u8>>;
    fn exists(&self, id: &BlobId) -> PortResult<bool>;
    fn delete(&self, id: &BlobId) -> PortResult<()>;
}

/// Text of a PDF together with the version of the extractor that produced it (FR-052).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfText {
    pub text: String,
    pub extractor_version: String,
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

/// Retrieves a web page, a file or a repository revision. Permission is checked by the caller
/// through [`PermitPort`] before any call.
pub trait FetchPort {
    fn fetch(&self, locator: &str) -> PortResult<Fetched>;
    fn list_revisions(&self, locator: &str) -> PortResult<Vec<String>>;
}

/// Whether a source is permitted for this project (FR-028).
pub trait PermitPort {
    fn is_permitted(&self, locator: &str) -> PortResult<bool>;
}

/// Who is calling and what they may do (FR-090, FR-091).
pub trait ActorPort {
    fn resolve(&self, caller: &str) -> PortResult<Actor>;
}
