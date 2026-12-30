//! Sources, the fingerprints of their versions and extracted texts, and their full copies
//! (data-model.md, "Sources and provenance").
//!
//! A version's id is derived by `brain-core` from the source id and the archive hash, so the
//! same bytes under another source are another version. A version is a record, not a copy: its
//! bytes and text are stored only as a full copy the user asked for ([`add_full_copy`]), whose
//! blob rows (hash and size) are shared. Nothing is updated or deleted here except the license
//! and the full-copy request of a source: a changed re-fetch is a new version (FR-007).

mod extractions;
mod full_copy;
mod listing;
mod locations;
mod ratings;

use brain_core::ids::{normalize_locator, BlobId, SourceId, SourceVersionId};
use brain_core::package::license::{KnownLicense, LicenseStatus};
use brain_core::ports::Timestamp;
use haex_crdt::CrdtTransaction;
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};

use crate::codec::{enum_text, exists, parse_enum, timestamp, uuid};
use crate::db::Query;
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;

pub use extractions::{
    add_extraction, extraction, extractions_of, NewExtraction, StoredExtraction,
};
pub use full_copy::{add_full_copy, full_copy, NewFullCopy, StoredFullCopy};
pub use listing::{version_overview, version_overviews, VersionOverview};
pub use locations::{blob_location, mark_blob_absent, record_blob_location, BlobLocation};
pub use ratings::{add_rating, add_relies_on, ratings, relies_on};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Primary,
    Secondary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    Web,
    TextFile,
    Pdf,
    Repository,
}

/// A full-copy file as the store knows it: the hash of its bytes and their size. The bytes live
/// behind `BlobPort`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredBlob {
    pub hash: BlobId,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct NewSource<'a> {
    pub id: SourceId,
    /// Stored normalised, so spelling variants of one locator find the same source.
    pub locator: &'a str,
    pub kind: SourceKind,
    pub ty: SourceType,
    pub publisher_id: Option<&'a str>,
    pub license: &'a LicenseStatus,
    pub license_text_ref: Option<&'a str>,
    /// The user asked to keep a full copy of every fetched version (FR-096).
    pub keep_full_copy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSource {
    pub id: SourceId,
    pub locator: String,
    pub kind: SourceKind,
    pub ty: SourceType,
    pub publisher_id: Option<String>,
    pub license: LicenseStatus,
    pub license_text_ref: Option<String>,
    pub keep_full_copy: bool,
}

/// A source fingerprint (FR-006): what identifies a fetched version, never its content.
#[derive(Debug, Clone)]
pub struct NewSourceVersion<'a> {
    pub source_id: SourceId,
    /// The sha256 of the original bytes, or for a repository of its locator and commit record.
    pub archive_hash: BlobId,
    /// Required, except for a repository version, which names a commit.
    pub byte_size: Option<u64>,
    pub content_type: Option<&'a str>,
    pub retrieved_at: Timestamp,
    pub retrieved_from: &'a str,
    /// Provenance, not current presence.
    pub acquired_on_device: &'a str,
    /// Exact commit id of a repository (FR-053).
    pub revision: Option<&'a str>,
    /// Pages of a PDF, where known (FR-052).
    pub page_count: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddedVersion {
    pub id: SourceVersionId,
    /// False when the source already had a version with these bytes; nothing changed then.
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSourceVersion {
    pub id: SourceVersionId,
    pub source_id: SourceId,
    pub archive_hash: BlobId,
    pub byte_size: Option<u64>,
    pub content_type: Option<String>,
    pub retrieved_at: Timestamp,
    pub retrieved_from: String,
    pub acquired_on_device: String,
    pub revision: Option<String>,
    pub page_count: Option<usize>,
}

type LicenseColumns = (
    &'static str,
    Option<String>,
    Option<bool>,
    Option<bool>,
    Option<bool>,
    Option<bool>,
);

fn license_columns(license: &LicenseStatus) -> LicenseColumns {
    match license {
        LicenseStatus::Known(k) => (
            "known",
            Some(k.name.clone()),
            Some(k.allows_redistribution),
            Some(k.allows_quotation),
            Some(k.requires_attribution),
            Some(k.requires_share_alike),
        ),
        LicenseStatus::Unknown => ("unknown", None, None, None, None, None),
    }
}

fn license_from(row: &Row<'_>, first: usize) -> StoreResult<LicenseStatus> {
    let status: String = row.get(first)?;
    if status == "unknown" {
        return Ok(LicenseStatus::Unknown);
    }
    let missing = |field| StoreError::Corrupt {
        field,
        reason: "a known license misses a term".into(),
    };
    Ok(LicenseStatus::Known(KnownLicense {
        name: row
            .get::<_, Option<String>>(first + 1)?
            .ok_or_else(|| missing("license_name"))?,
        allows_redistribution: row
            .get::<_, Option<bool>>(first + 2)?
            .ok_or_else(|| missing("license_allows_redistribution"))?,
        allows_quotation: row
            .get::<_, Option<bool>>(first + 3)?
            .ok_or_else(|| missing("license_allows_quotation"))?,
        requires_attribution: row
            .get::<_, Option<bool>>(first + 4)?
            .ok_or_else(|| missing("license_requires_attribution"))?,
        requires_share_alike: row
            .get::<_, Option<bool>>(first + 5)?
            .ok_or_else(|| missing("license_requires_share_alike"))?,
    }))
}

pub fn add_source(tx: &mut CrdtTransaction<'_>, source: &NewSource<'_>) -> StoreResult<()> {
    let (status, name, redistribution, quotation, attribution, share_alike) =
        license_columns(source.license);
    tx.execute(
        "INSERT INTO source (id, origin_id, locator, kind, type, publisher_id, license_status,
                             license_name, license_allows_redistribution, license_allows_quotation,
                             license_requires_attribution, license_requires_share_alike,
                             license_text_ref, keep_full_copy)
         VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            source.id.to_string(),
            normalize_locator(source.locator),
            enum_text(&source.kind),
            enum_text(&source.ty),
            source.publisher_id,
            status,
            name,
            redistribution,
            quotation,
            attribution,
            share_alike,
            source.license_text_ref,
            source.keep_full_copy,
        ],
    )?;
    Ok(())
}

/// Records the user's request to keep, or no longer keep, a full copy of every version of the
/// source fetched from now on (FR-096). Full copies already made stay.
pub fn set_keep_full_copy(
    tx: &mut CrdtTransaction<'_>,
    id: SourceId,
    keep: bool,
) -> StoreResult<()> {
    let changed = tx.execute(
        "UPDATE source SET keep_full_copy = ?2 WHERE id = ?1",
        params![id.to_string(), keep],
    )?;
    if changed == 0 {
        return Err(not_found("source", id));
    }
    Ok(())
}

/// Establishes the license of a source later, for example once its terms were read. An unknown
/// license is never replaced by an assumed one: callers pass what the source states.
pub fn set_license(
    tx: &mut CrdtTransaction<'_>,
    id: SourceId,
    license: &LicenseStatus,
    text_ref: Option<&str>,
) -> StoreResult<()> {
    let (status, name, redistribution, quotation, attribution, share_alike) =
        license_columns(license);
    let changed = tx.execute(
        "UPDATE source SET license_status = ?2, license_name = ?3, license_allows_redistribution = ?4,
                license_allows_quotation = ?5, license_requires_attribution = ?6,
                license_requires_share_alike = ?7, license_text_ref = ?8
         WHERE id = ?1",
        params![
            id.to_string(),
            status,
            name,
            redistribution,
            quotation,
            attribution,
            share_alike,
            text_ref
        ],
    )?;
    if changed == 0 {
        return Err(not_found("source", id));
    }
    Ok(())
}

pub fn source(db: &mut impl Query, id: SourceId) -> StoreResult<StoredSource> {
    db.query_row(
        "SELECT locator, kind, type, publisher_id, license_status, license_name,
                license_allows_redistribution, license_allows_quotation,
                license_requires_attribution, license_requires_share_alike, license_text_ref,
                keep_full_copy
         FROM source WHERE id = ?1",
        &[&id.to_string()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                license_from(row, 4),
                row.get::<_, Option<String>>(10)?,
                row.get::<_, bool>(11)?,
            ))
        },
    )?
    .ok_or_else(|| not_found("source", id))
    .and_then(
        |(locator, kind, ty, publisher_id, license, license_text_ref, keep_full_copy)| {
            Ok(StoredSource {
                id,
                locator,
                kind: parse_enum("source kind", &kind)?,
                ty: parse_enum("source type", &ty)?,
                publisher_id,
                license: license?,
                license_text_ref,
                keep_full_copy,
            })
        },
    )
}

/// The source with this locator (after normalisation), the smallest id when several share it.
pub fn find_source_by_locator(db: &mut impl Query, locator: &str) -> StoreResult<Option<SourceId>> {
    let found: Option<String> = db.query_row(
        "SELECT id FROM source WHERE locator = ?1 ORDER BY id LIMIT 1",
        &[&normalize_locator(locator)],
        |row| row.get(0),
    )?;
    found
        .map(|id| uuid("source id", &id).map(SourceId::from_uuid))
        .transpose()
}

/// Every source with this locator (after normalisation), in id order.
pub fn source_ids_by_locator(db: &mut impl Query, locator: &str) -> StoreResult<Vec<SourceId>> {
    db.query_map(
        "SELECT id FROM source WHERE locator = ?1 ORDER BY id",
        &[&normalize_locator(locator)],
        |row| row.get::<_, String>(0),
    )?
    .into_iter()
    .map(|id| uuid("source id", &id).map(SourceId::from_uuid))
    .collect()
}

/// Adds the fingerprint of a fetched version. The same hash under the same source is the
/// version that exists already; the same bytes under another source are another version. A
/// repository version needs its exact commit, and its archive hash must be the record of the
/// source's locator and that commit; any other version needs its byte size.
pub fn add_source_version(
    tx: &mut CrdtTransaction<'_>,
    version: &NewSourceVersion<'_>,
) -> StoreResult<AddedVersion> {
    let source = version.source_id.to_string();
    let stored: Option<(String, String)> = tx.query_row(
        "SELECT type, locator FROM source WHERE id = ?1",
        &[&source],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((source_type, locator)) = stored else {
        return Err(not_found("source", source));
    };
    if source_type == "repository" {
        let revision = version.revision.unwrap_or_default();
        if BlobId::of_repository_commit(&locator, revision)? != version.archive_hash {
            return Err(invalid(
                "archive hash",
                "a repository version is the record of its locator and exact commit",
            ));
        }
    } else if version.byte_size.is_none() {
        return Err(invalid(
            "byte size",
            "a source version records its byte size",
        ));
    }
    let id = SourceVersionId::derive(&version.source_id, &version.archive_hash);
    if exists(
        tx,
        "SELECT 1 FROM removed_content WHERE id = ?1 AND kind = 'source_version'",
        &[&id.to_string()],
    )? {
        return Err(StoreError::Removed {
            what: "source version",
            id: id.to_string(),
        });
    }
    if exists(
        tx,
        "SELECT 1 FROM source_version WHERE id = ?1",
        &[&id.to_string()],
    )? {
        return Ok(AddedVersion { id, created: false });
    }
    tx.execute(
        "INSERT INTO source_version (id, source_id, archive_hash, byte_size, content_type,
                                     retrieved_at, retrieved_from, acquired_on_device, revision,
                                     page_count)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id.to_string(),
            source,
            version.archive_hash.as_str(),
            version
                .byte_size
                .map(|size| to_i64(size, "byte size"))
                .transpose()?,
            version.content_type,
            time::to_text(version.retrieved_at),
            version.retrieved_from,
            version.acquired_on_device,
            version.revision,
            version
                .page_count
                .map(|pages| to_i64(pages as u64, "page count"))
                .transpose()?,
        ],
    )?;
    Ok(AddedVersion { id, created: true })
}

fn to_i64(value: u64, field: &'static str) -> StoreResult<i64> {
    i64::try_from(value).map_err(|_| invalid(field, "too large"))
}

const VERSION_COLUMNS: &str = "id, source_id, archive_hash, byte_size, content_type, retrieved_at,
     retrieved_from, acquired_on_device, revision, page_count";

fn version_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<StoredSourceVersion>> {
    let id: String = row.get(0)?;
    let source: String = row.get(1)?;
    let archive_hash: String = row.get(2)?;
    let byte_size: Option<i64> = row.get(3)?;
    let retrieved_at: String = row.get(5)?;
    let page_count: Option<i64> = row.get(9)?;
    let build = || -> StoreResult<StoredSourceVersion> {
        let negative = |field| StoreError::Corrupt {
            field,
            reason: "a count is negative".into(),
        };
        Ok(StoredSourceVersion {
            id: SourceVersionId::from_uuid(uuid("source version id", &id)?),
            source_id: SourceId::from_uuid(uuid("source id", &source)?),
            archive_hash: blob_id(&archive_hash)?,
            byte_size: byte_size
                .map(|size| u64::try_from(size).map_err(|_| negative("byte_size")))
                .transpose()?,
            content_type: row.get(4)?,
            retrieved_at: timestamp("retrieved_at", &retrieved_at)?,
            retrieved_from: row.get(6)?,
            acquired_on_device: row.get(7)?,
            revision: row.get(8)?,
            page_count: page_count
                .map(|pages| usize::try_from(pages).map_err(|_| negative("page_count")))
                .transpose()?,
        })
    };
    Ok(build())
}

pub(crate) fn blob_id(text: &str) -> StoreResult<BlobId> {
    BlobId::parse(text).map_err(StoreError::from)
}

pub fn source_version(
    db: &mut impl Query,
    id: SourceVersionId,
) -> StoreResult<StoredSourceVersion> {
    db.query_row(
        &format!("SELECT {VERSION_COLUMNS} FROM source_version WHERE id = ?1"),
        &[&id.to_string()],
        version_from,
    )?
    .ok_or_else(|| not_found("source version", id))?
}

/// Every version of a source, oldest retrieval first.
pub fn versions_of(db: &mut impl Query, source: SourceId) -> StoreResult<Vec<StoredSourceVersion>> {
    db.query_map(
        &format!(
            "SELECT {VERSION_COLUMNS} FROM source_version WHERE source_id = ?1
             ORDER BY retrieved_at, id"
        ),
        &[&source.to_string()],
        version_from,
    )?
    .into_iter()
    .collect()
}
