//! Ids and fingerprints of extracted text and repository versions (FR-006, FR-053): a source
//! extraction is one interpretation of a source version, and a repository version is fixed by its
//! exact commit.

use super::{derive_id, normalize_locator, BlobId, SourceExtractionId, SourceVersionId, TextHash};
use crate::error::ValidationError;

impl BlobId {
    /// The `archive_hash` of a repository version (FR-006, FR-053): the sha256 of the canonical
    /// record
    ///
    /// ```text
    /// haex-brain repository version 1\n
    /// locator <normalised locator>\n
    /// commit <commit id>\n
    /// ```
    ///
    /// so that the same commit of the same repository has the same hash in every wiki. The
    /// commit id must be exact (40 or 64 lowercase hex digits); a branch, a tag or an
    /// abbreviated id is refused. The locator must not be empty or hold control characters.
    pub fn of_repository_commit(locator: &str, commit: &str) -> Result<Self, ValidationError> {
        if !is_exact_commit_id(commit) {
            return Err(ValidationError::InvalidValue {
                field: "commit",
                reason: "expected a full commit id of 40 or 64 lowercase hex digits".into(),
            });
        }
        let locator = normalize_locator(locator);
        if locator.is_empty() || locator.chars().any(char::is_control) {
            return Err(ValidationError::InvalidValue {
                field: "locator",
                reason: "a repository locator is non-empty and holds no control characters".into(),
            });
        }
        let record =
            format!("haex-brain repository version 1\nlocator {locator}\ncommit {commit}\n");
        Ok(Self::of(record.as_bytes()))
    }
}

/// Whether `commit` is a full object id in lowercase hex: 40 digits for SHA-1, 64 for SHA-256.
/// Branch names, tags and abbreviated ids are not exact: they can point elsewhere tomorrow.
pub fn is_exact_commit_id(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64)
        && commit
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// A file path inside a repository, relative to its root, with `/` between plain components.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RepositoryPath(String);

impl RepositoryPath {
    pub fn parse(path: &str) -> Result<Self, ValidationError> {
        let plain = !path.is_empty()
            && !path.contains(['\\', '\0'])
            && path
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        if plain {
            Ok(Self(path.to_owned()))
        } else {
            Err(ValidationError::InvalidValue {
                field: "repository path",
                reason: "expected a relative path of plain components separated by '/'".into(),
            })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What identifies one extracted text of a source version (FR-006): the hash of its normalized
/// text and the versions of the extractor and the normalizer that produced it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ExtractionFingerprint {
    text_hash: TextHash,
    extractor_version: String,
    normalizer_version: String,
}

impl ExtractionFingerprint {
    pub fn new(
        text_hash: TextHash,
        extractor_version: &str,
        normalizer_version: &str,
    ) -> Result<Self, ValidationError> {
        if extractor_version.trim().is_empty() {
            return Err(ValidationError::EmptyField("extractor_version"));
        }
        if normalizer_version.trim().is_empty() {
            return Err(ValidationError::EmptyField("normalizer_version"));
        }
        Ok(Self {
            text_hash,
            extractor_version: extractor_version.to_owned(),
            normalizer_version: normalizer_version.to_owned(),
        })
    }

    pub fn text_hash(&self) -> &TextHash {
        &self.text_hash
    }

    pub fn extractor_version(&self) -> &str {
        &self.extractor_version
    }

    pub fn normalizer_version(&self) -> &str {
        &self.normalizer_version
    }
}

impl SourceExtractionId {
    /// One interpretation of a source version: the same version, path and fingerprint always
    /// give the same id; another extractor or normalizer version, another text hash or another
    /// file of the same commit gives another one (FR-006, FR-097).
    pub fn derive(
        version: &SourceVersionId,
        path: Option<&RepositoryPath>,
        fingerprint: &ExtractionFingerprint,
    ) -> Self {
        // The tag keeps "no path" apart from every path.
        let (tag, path): (&[u8], &[u8]) = match path {
            None => (b"document", b""),
            Some(path) => (b"repository-file", path.as_str().as_bytes()),
        };
        Self(derive_id(
            "source-extraction",
            &[
                version.0.as_bytes(),
                tag,
                path,
                fingerprint.extractor_version.as_bytes(),
                fingerprint.normalizer_version.as_bytes(),
                fingerprint.text_hash.as_str().as_bytes(),
            ],
        ))
    }
}
