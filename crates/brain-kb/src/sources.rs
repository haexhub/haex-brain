//! Fetching a source and recording its fingerprint (FR-006, FR-028): permission first, through
//! `brain-sources`, with no transaction open; the source, a new version and the extraction are
//! then written in one of the host's write transactions.
//! The extracted text is handed back in memory for the quote check and the excerpt of the caller
//! and kept nowhere.

use brain_core::actor::Actor;
use brain_core::ids::{normalize_locator, RepositoryPath, SourceId, SourceVersionId};
use brain_core::package::license::LicenseStatus;
use brain_sources::archive::{Archived, Extraction, SourceFetch, SourceRef};
use brain_sources::{git, pdf_port, web};
use brain_store::archive_report;
use brain_store::db::{CrdtTransaction, Transactions};
use brain_store::source_repo::{
    self, NewExtraction, NewFullCopy, NewSource, NewSourceVersion, SourceKind, SourceType,
    StoredBlob, StoredSource, StoredSourceVersion,
};

use crate::access::require_propose;
use crate::env::Env;
use crate::error::{KbError, KbResult};

/// One file of a repository at an exact commit (FR-053).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryFile {
    pub revision: String,
    pub path: RepositoryPath,
}

/// A source to fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRequest {
    pub locator: String,
    /// The type of a source not seen before; a known source keeps the type it was stored with.
    pub ty: SourceType,
    /// Required for a repository.
    pub file: Option<RepositoryFile>,
}

impl SourceRequest {
    /// Two requests fetch the same text when they name the same locator and file.
    pub(crate) fn same_text(&self, other: &SourceRequest) -> bool {
        normalize_locator(&self.locator) == normalize_locator(&other.locator)
            && self.file == other.file
    }
}

/// A fetched source: what is stored about it, and its extracted text for this call only.
#[derive(Debug, Clone)]
pub struct FetchedSource {
    pub source: StoredSource,
    pub version: StoredSourceVersion,
    pub new_source: bool,
    pub new_version: bool,
    pub extraction: Extraction,
}

/// Fetches a source and records its fingerprint. Anyone who may propose may add a source;
/// whether it may be fetched is the project's permission alone (FR-028).
pub fn add_source(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    request: &SourceRequest,
) -> KbResult<FetchedSource> {
    require_propose(actor, "add a source")?;
    fetch_and_record(db, env, request, false)
}

/// Fetches and records a source: one read of what is known about it, the fetch with no
/// transaction open, then one write. With `keep_full_copy` the source is set to keep a full copy,
/// in the transaction that records this fetch, so a fetch that fails changes nothing. The write
/// looks up every source under the locator again and fails with [`KbError::ChangedWhileFetching`]
/// when the set differs from the read; a version recorded meanwhile is the same row.
pub(crate) fn fetch_and_record(
    db: &impl Transactions,
    env: &Env<'_>,
    request: &SourceRequest,
    keep_full_copy: bool,
) -> KbResult<FetchedSource> {
    let (known, versions) = db.read(|r| -> KbResult<_> {
        let known = match source_repo::find_source_by_locator(r, &request.locator)? {
            Some(id) => Some(source_repo::source(r, id)?),
            None => None,
        };
        let versions: Vec<SourceVersionId> = match &known {
            Some(source) => source_repo::versions_of(r, source.id)?
                .iter()
                .map(|version| version.id)
                .collect(),
            None => Vec::new(),
        };
        Ok((known, versions))
    })?;
    let (id, ty, kept) = match &known {
        Some(source) => (source.id, source.ty, source.keep_full_copy),
        None => (SourceId::new_random(), request.ty, false),
    };
    let source_ref = SourceRef {
        id,
        locator: &request.locator,
        known_versions: &versions,
        keep_full_copy: kept || keep_full_copy,
    };
    let fetched = fetch(env, &source_ref, ty, request.file.as_ref())?;
    let (source, version, new_version) = db.write(|tx| -> KbResult<_> {
        // The fetched version's id derives from the source id, so a source another device added
        // under this locator since the read leaves the fetch under the wrong source.
        let expected = known.as_ref().map(|source| source.id);
        let expected = expected.into_iter().collect::<Vec<_>>();
        if source_repo::source_ids_by_locator(tx, &request.locator)? != expected {
            return Err(KbError::ChangedWhileFetching {
                locator: request.locator.clone(),
            });
        }
        if known.is_none() {
            source_repo::add_source(
                tx,
                &NewSource {
                    id,
                    locator: &request.locator,
                    kind: SourceKind::Primary,
                    ty,
                    publisher_id: None,
                    license: &LicenseStatus::Unknown,
                    license_text_ref: None,
                    keep_full_copy,
                },
            )?;
        } else if keep_full_copy && !kept {
            source_repo::set_keep_full_copy(tx, id, true)?;
        }
        let (version, new_version) = record_version(tx, env, &fetched)?;
        Ok((
            source_repo::source(tx, id)?,
            source_repo::source_version(tx, version)?,
            new_version,
        ))
    })?;
    Ok(FetchedSource {
        source,
        version,
        new_source: known.is_none(),
        new_version,
        extraction: fetched.extraction,
    })
}

/// Fetches through the reader of the source's type; permission is asked first, by
/// `brain-sources`, before any other port.
pub(crate) fn fetch(
    env: &Env<'_>,
    source: &SourceRef<'_>,
    ty: SourceType,
    file: Option<&RepositoryFile>,
) -> KbResult<SourceFetch> {
    let archiver = env.archiver();
    let fetched = match (ty, file) {
        (SourceType::Web, _) => web::archive_web_page(&archiver, source),
        (SourceType::TextFile, _) => web::archive_text_file(&archiver, source),
        (SourceType::Pdf, _) => pdf_port::archive_pdf(&archiver, env.pdf, source),
        (SourceType::Repository, Some(file)) => {
            git::archive_repository_file(&archiver, source, &file.revision, &file.path)
        }
        (SourceType::Repository, None) => {
            return Err(KbError::Invalid(format!(
                "repository {} needs an exact commit and a file",
                source.locator
            )))
        }
    };
    Ok(fetched?)
}

/// Writes a new version's fingerprint, the extraction and, while the user keeps a full copy of
/// the source, its files' rows. Returns the version and whether it is new.
pub(crate) fn record_version(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    fetched: &SourceFetch,
) -> KbResult<(SourceVersionId, bool)> {
    let (version, new_version) = match &fetched.version {
        Archived::New(new) => {
            let added = source_repo::add_source_version(
                tx,
                &NewSourceVersion {
                    source_id: new.source_id,
                    archive_hash: new.archive_hash.clone(),
                    byte_size: new.byte_size,
                    content_type: new.content_type.as_deref(),
                    retrieved_at: new.retrieved_at,
                    retrieved_from: &new.retrieved_from,
                    acquired_on_device: &new.acquired_on_device,
                    revision: new.revision.as_deref(),
                    page_count: new.page_count,
                },
            )?;
            (added.id, added.created)
        }
        Archived::Unchanged(id) => (*id, false),
    };
    let extraction = &fetched.extraction;
    source_repo::add_extraction(
        tx,
        &NewExtraction {
            source_version: version,
            path: extraction.path.as_ref(),
            fingerprint: &extraction.fingerprint,
        },
    )?;
    if let Some(copy) = &fetched.full_copy {
        let blob = |blob: &brain_sources::archive::BlobRef| StoredBlob {
            hash: blob.hash.clone(),
            size: blob.size,
        };
        let texts: Vec<_> = copy
            .text
            .iter()
            .map(|text| (extraction.id, blob(text)))
            .collect();
        source_repo::add_full_copy(
            tx,
            &NewFullCopy {
                source_version: version,
                original: &blob(&copy.original),
                texts: &texts,
                requested_at: env.clock.now(),
                made_on_device: env.device,
            },
        )?;
        // This device now holds the files; `BlobPort` files each one under its hash.
        for file in std::iter::once(&copy.original).chain(&copy.text) {
            archive_report::file_added(tx, env.device, &file.hash, file.hash.as_str(), env.clock)?;
        }
    }
    Ok((version, new_version))
}
