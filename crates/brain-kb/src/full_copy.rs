//! A full copy on the user's request (FR-096): only the user may ask (FR-090). The source is
//! fetched again with the request set; with unchanged original bytes the copy belongs to the
//! version that exists, with changed bytes to the new version, and the result names the earlier
//! version that could not receive one. A source that cannot be fetched gets no copy, keeps no
//! request, and the result says why. A repository has none: its commit can be fetched again.

use brain_core::actor::Actor;
use brain_core::error::PortError;
use brain_core::ids::{BlobId, SourceId, SourceVersionId};
use brain_sources::archive::SourcesError;
use brain_store::db::Transactions;
use brain_store::source_repo::{self, SourceType, StoredSource, StoredSourceVersion};

use crate::access::require_user;
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::sources::{fetch_and_record, FetchedSource, SourceRequest};

/// What a full-copy request achieved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FullCopyOutcome {
    /// The copy belongs to `version`: the version that exists, or a source's first version.
    Kept {
        version: SourceVersionId,
        original: BlobId,
    },
    /// The bytes changed: the new `version` received the copy, `earlier` could not.
    KeptForNewVersion {
        version: SourceVersionId,
        original: BlobId,
        earlier: SourceVersionId,
    },
    /// The source could not be fetched; no copy was made.
    NotMade { reason: String },
}

#[derive(Debug, Clone)]
pub struct FullCopyResult {
    pub source: StoredSource,
    pub outcome: FullCopyOutcome,
    /// The fetch that made the copy, with its extracted text for this call only.
    pub fetched: Option<FetchedSource>,
}

/// Keeps a full copy of a stored source.
pub fn keep_full_copy(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    source: SourceId,
) -> KbResult<FullCopyResult> {
    require_user(actor, "request a full copy")?;
    let stored = db.read(|r| -> KbResult<_> { Ok(source_repo::source(r, source)?) })?;
    let request = SourceRequest {
        locator: stored.locator.clone(),
        ty: stored.ty,
        file: None,
    };
    match fetch_keeping_copy(db, env, &request) {
        // The port failed: unreachable. A refusal of permission stays an error.
        Err(KbError::Sources(SourcesError::Port(error)))
            if !matches!(error, PortError::NotPermitted { .. }) =>
        {
            Ok(FullCopyResult {
                source: stored,
                outcome: FullCopyOutcome::NotMade {
                    reason: error.to_string(),
                },
                fetched: None,
            })
        }
        result => result,
    }
}

/// Adds a source and keeps its full copy. A source that is already stored is treated like
/// [`keep_full_copy`], except that a failed fetch is an error, as it is for any source added.
pub fn add_source_keeping_full_copy(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    request: &SourceRequest,
) -> KbResult<FullCopyResult> {
    require_user(actor, "request a full copy")?;
    fetch_keeping_copy(db, env, request)
}

fn fetch_keeping_copy(
    db: &impl Transactions,
    env: &Env<'_>,
    request: &SourceRequest,
) -> KbResult<FullCopyResult> {
    let (ty, latest) = db.read(|r| -> KbResult<_> {
        let known = match source_repo::find_source_by_locator(r, &request.locator)? {
            Some(id) => Some(source_repo::source(r, id)?),
            None => None,
        };
        let latest: Option<StoredSourceVersion> = match &known {
            Some(source) => source_repo::versions_of(r, source.id)?.pop(),
            None => None,
        };
        Ok((
            known.as_ref().map_or(request.ty, |source| source.ty),
            latest,
        ))
    })?;
    if ty == SourceType::Repository {
        return Err(KbError::Invalid(format!(
            "repository {} has no full copy: its commit can be fetched again",
            request.locator
        )));
    }
    let fetched = fetch_and_record(db, env, request, true)?;
    let version = fetched.version.id;
    let (original, earlier) = db.read(|r| -> KbResult<_> {
        let original = source_repo::full_copy(r, version)?
            .ok_or_else(|| KbError::Invalid(format!("no full copy was recorded for {version}")))?
            .original;
        let earlier = match &latest {
            Some(latest) if fetched.new_version => source_repo::full_copy(r, latest.id)?
                .is_none()
                .then_some(latest.id),
            _ => None,
        };
        Ok((original, earlier))
    })?;
    let outcome = match earlier {
        Some(earlier) => FullCopyOutcome::KeptForNewVersion {
            version,
            original,
            earlier,
        },
        None => FullCopyOutcome::Kept { version, original },
    };
    Ok(FullCopyResult {
        source: fetched.source.clone(),
        outcome,
        fetched: Some(fetched),
    })
}
