//! Stable, portable identifiers (research R4, FR-082).
//!
//! Random UUIDs identify what a wiki creates itself. A source version, a source extraction, a
//! quote and a model identity get UUIDs *derived* from their content, so the same inputs always
//! give the same id. Experts, wikis and pages, which two devices may create offline, get ids
//! derived from their natural keys, so concurrent creation yields one row instead of a sync
//! conflict.
//! `source_id` is random per wiki; ids derived from it are therefore local to a wiki. Matching
//! across wikis goes through [`CrossWikiKey`] (archive hash, normalised locator, normalised
//! span) and never through these ids.

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::ValidationError;

mod extraction;
mod row_ids;

pub use extraction::{is_exact_commit_id, ExtractionFingerprint, RepositoryPath};
pub use row_ids::{
    derive_archive_location_report_id, derive_claim_derivation_id, derive_claim_frame_id,
    derive_claim_quote_id, derive_disagreement_settlement_id, derive_full_copy_extraction_id,
    derive_full_copy_id, derive_model_record_input_id, derive_page_link_id,
    derive_page_version_claim_ref_id, derive_page_version_link_id, derive_page_version_parent_id,
    derive_page_version_property_id, derive_page_version_tag_id,
    derive_proposal_payload_removal_id, derive_relies_on_id, derive_removed_content_blob_id,
    derive_structured_value_id, derive_user_position_claim_id,
};

#[cfg(test)]
#[path = "ids_tests.rs"]
mod ids_tests;

/// A fresh time-sortable id for content the wiki creates itself.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
}

/// UUIDv5 over length-prefixed parts, in a namespace that belongs to `kind` alone.
pub(crate) fn derive_id(kind: &str, parts: &[&[u8]]) -> Uuid {
    let namespace = Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("haex-brain:{kind}").as_bytes(),
    );
    let mut name = Vec::new();
    for part in parts {
        name.extend_from_slice(&(part.len() as u64).to_be_bytes());
        name.extend_from_slice(part);
    }
    Uuid::new_v5(&namespace, &name)
}

/// The id of the expert with this name, trimmed. Equal ids mean equal trimmed names, so two
/// devices that add the same expert create the same row.
pub fn derive_expert_id(name: &str) -> Uuid {
    derive_id("expert", &[name.trim().as_bytes()])
}

/// The id of the one wiki of an expert (FR-001): equal ids mean the same expert, exactly as the
/// `UNIQUE (expert_id)` of the wiki table.
pub fn derive_wiki_id(expert: Uuid) -> Uuid {
    derive_id("wiki", &[expert.as_bytes()])
}

macro_rules! uuid_newtype {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            pub fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            pub fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

uuid_newtype!(
    /// Random id of a source; local to one wiki.
    SourceId
);
uuid_newtype!(
    /// Derived from a source id and the hash of the archived bytes; local to one wiki.
    SourceVersionId
);
uuid_newtype!(
    /// Derived from a source-version id, the repository file path if any, and the extraction
    /// fingerprint of one extracted text; local to one wiki.
    SourceExtractionId
);
uuid_newtype!(
    /// Derived from a source-extraction id (or, in the earlier derivation, a source-version id)
    /// and a normalised span; local to one wiki.
    QuoteId
);
uuid_newtype!(
    /// Derived from every field of a model identity.
    ModelIdentityId
);
uuid_newtype!(
    /// Random id of a claim.
    ClaimId
);
uuid_newtype!(
    /// Derived from the wiki id and the trimmed title; a frame is a page of kind `frame`.
    PageId
);
uuid_newtype!(
    /// Random id of a version of a page's text; a page edited on two devices gets two versions.
    PageVersionId
);
uuid_newtype!(
    /// Derived from the two claims, so that every device gives their disagreement the same id.
    DisagreementId
);

impl DisagreementId {
    /// The order of the claims does not matter.
    pub fn between(a: ClaimId, b: ClaimId) -> Self {
        Self(derive_id(
            "disagreement",
            &[a.min(b).0.as_bytes(), a.max(b).0.as_bytes()],
        ))
    }
}

impl PageVersionId {
    pub fn new_random() -> Self {
        Self(new_id())
    }
}

impl ClaimId {
    pub fn new_random() -> Self {
        Self(new_id())
    }
}

impl PageId {
    /// The id of the page with this title, trimmed, in a wiki: equal ids mean the same wiki and
    /// the same trimmed title, exactly as the `UNIQUE (wiki_id, title)` of the page table for
    /// titles stored trimmed.
    pub fn derive(wiki: Uuid, title: &str) -> Self {
        Self(derive_id(
            "page",
            &[wiki.as_bytes(), title.trim().as_bytes()],
        ))
    }
}

impl SourceId {
    pub fn new_random() -> Self {
        Self(new_id())
    }
}

impl SourceVersionId {
    /// The same source and the same archived bytes always give the same version id; the same
    /// bytes under another source give another one (identical bytes from different sources stay
    /// distinct versions while sharing blob storage).
    pub fn derive(source: &SourceId, archive_hash: &ArchiveHash) -> Self {
        Self(derive_id(
            "source-version",
            &[source.0.as_bytes(), archive_hash.as_str().as_bytes()],
        ))
    }
}

impl QuoteId {
    /// The id of a quote at `span` of the normalized text of one extraction (data-model): offsets
    /// of another extraction, or of another file of a repository, can never give the same id.
    pub fn derive_in_extraction(extraction: &SourceExtractionId, span: &NormalizedSpan) -> Self {
        Self(derive_id(
            "quote-in-extraction",
            &[
                extraction.0.as_bytes(),
                &span.start().to_be_bytes(),
                &span.end().to_be_bytes(),
            ],
        ))
    }
}

/// Lowercase hex sha256 of stored bytes. The hash alone identifies a blob.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct BlobId(String);

/// The hash of the original bytes of a source version, or for a repository the hash of its
/// canonical commit record ([`BlobId::of_repository_commit`]).
pub type ArchiveHash = BlobId;

/// The sha256 of the normalized text of one extraction.
pub type TextHash = BlobId;

impl BlobId {
    pub fn of(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
        Self(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    pub fn parse(hex: &str) -> Result<Self, ValidationError> {
        let valid = hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if valid {
            Ok(Self(hex.to_owned()))
        } else {
            Err(ValidationError::InvalidValue {
                field: "sha256",
                reason: "expected 64 lowercase hex digits".into(),
            })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for BlobId {
    type Error = ValidationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl<'de> Deserialize<'de> for BlobId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for BlobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A non-empty span `start..end` in the normalised extracted text of a source version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct NormalizedSpan {
    start: u64,
    end: u64,
}

#[derive(Deserialize)]
struct NormalizedSpanRepr {
    start: u64,
    end: u64,
}

impl TryFrom<NormalizedSpanRepr> for NormalizedSpan {
    type Error = ValidationError;

    fn try_from(value: NormalizedSpanRepr) -> Result<Self, Self::Error> {
        Self::new(value.start, value.end)
    }
}

impl<'de> Deserialize<'de> for NormalizedSpan {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = NormalizedSpanRepr::deserialize(deserializer)?;
        Self::try_from(value).map_err(serde::de::Error::custom)
    }
}

impl NormalizedSpan {
    pub fn new(start: u64, end: u64) -> Result<Self, ValidationError> {
        if end > start {
            Ok(Self { start, end })
        } else {
            Err(ValidationError::InvalidValue {
                field: "span",
                reason: format!("end {end} must be greater than start {start}"),
            })
        }
    }

    pub fn start(&self) -> u64 {
        self.start
    }

    pub fn end(&self) -> u64 {
        self.end
    }
}

/// The id of an entity and the id it has in the package it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityIds {
    id: Uuid,
    origin_id: Uuid,
}

impl EntityIds {
    /// Own content: `origin_id` equals `id`.
    pub fn own(id: Uuid) -> Self {
        Self { id, origin_id: id }
    }

    /// Imported content keeps the id it had in its package, so a re-import is idempotent.
    pub fn imported(id: Uuid, origin_id: Uuid) -> Self {
        Self { id, origin_id }
    }

    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn origin_id(&self) -> Uuid {
        self.origin_id
    }
}

/// Folds spelling variants of a source locator: scheme and host in lowercase, default port,
/// fragment and trailing slashes removed. Anything that is not a URL is only trimmed and loses
/// trailing slashes.
pub fn normalize_locator(locator: &str) -> String {
    let locator = locator.trim();
    let Some((scheme, rest)) = locator.split_once("://") else {
        return locator.trim_end_matches('/').to_owned();
    };
    let scheme = scheme.to_ascii_lowercase();
    let rest = rest.split('#').next().unwrap_or_default();
    let (authority, tail) = match rest.find(['/', '?']) {
        Some(index) => rest.split_at(index),
        None => (rest, ""),
    };
    let (userinfo, host_port) = authority
        .rsplit_once('@')
        .map_or((None, authority), |(userinfo, host_port)| {
            (Some(userinfo), host_port)
        });
    let host_end = if host_port.starts_with('[') {
        host_port.find(']').map(|index| index + 1)
    } else {
        host_port.rfind(':').filter(|index| {
            host_port[index + 1..]
                .bytes()
                .all(|byte| byte.is_ascii_digit())
        })
    }
    .unwrap_or(host_port.len());
    let host = host_port[..host_end].to_ascii_lowercase();
    let port = &host_port[host_end..];
    let mut authority = match userinfo {
        Some(userinfo) => format!("{userinfo}@{host}{port}"),
        None => format!("{host}{port}"),
    };
    let default_port = match scheme.as_str() {
        "http" => ":80",
        "https" => ":443",
        _ => "",
    };
    if !default_port.is_empty() && authority.ends_with(default_port) {
        authority.truncate(authority.len() - default_port.len());
    }
    let tail = match tail.split_once('?') {
        Some((path, query)) => format!("{}?{query}", path.trim_end_matches('/')),
        None => tail.trim_end_matches('/').to_owned(),
    };
    format!("{scheme}://{authority}{tail}")
}

/// What two wikis compare to decide that they hold the same quoted passage: the hash of the
/// archived bytes, the normalised source locator and the normalised span. Local ids take no part.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct CrossWikiKey {
    archive_hash: ArchiveHash,
    locator: String,
    span: NormalizedSpan,
}

#[derive(Deserialize)]
struct CrossWikiKeyRepr {
    archive_hash: ArchiveHash,
    locator: String,
    span: NormalizedSpan,
}

impl From<CrossWikiKeyRepr> for CrossWikiKey {
    fn from(value: CrossWikiKeyRepr) -> Self {
        Self::new(value.archive_hash, &value.locator, value.span)
    }
}

impl<'de> Deserialize<'de> for CrossWikiKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = CrossWikiKeyRepr::deserialize(deserializer)?;
        Ok(Self::from(value))
    }
}

impl CrossWikiKey {
    pub fn new(archive_hash: ArchiveHash, locator: &str, span: NormalizedSpan) -> Self {
        Self {
            archive_hash,
            locator: normalize_locator(locator),
            span,
        }
    }

    pub fn matches(&self, other: &Self) -> bool {
        self == other
    }
}
