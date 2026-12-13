//! Sources, their archived versions and blob metadata (data-model.md, "Sources and provenance").
//!
//! A version's id is derived by `brain-core` from the source id and the archived-byte hash, so
//! the same bytes under another source are another version, while the blob row (hash and size) is
//! shared. Nothing is updated or deleted here: a changed re-fetch is a new version (FR-007).

mod locations;
mod ratings;

use brain_core::ids::{normalize_locator, BlobId, SourceId, SourceVersionId};
use brain_core::package::license::{KnownLicense, LicenseStatus};
use brain_core::ports::Timestamp;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::codec::{enum_text, exists, parse_enum, timestamp, uuid};
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;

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

/// A blob as the store knows it: the hash of its bytes and their size. The bytes live behind
/// `BlobPort`.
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
}

#[derive(Debug, Clone)]
pub struct NewSourceVersion<'a> {
    pub source_id: SourceId,
    /// The archived bytes; their hash is the `archive_hash` of the version.
    pub original: StoredBlob,
    /// The extracted text where it is not the original itself (PDFs, FR-052).
    pub text: Option<StoredBlob>,
    pub retrieved_at: Timestamp,
    pub retrieved_from: &'a str,
    /// Provenance, not current presence.
    pub acquired_on_device: &'a str,
    /// Exact revision identifier of a repository (FR-053).
    pub revision: Option<&'a str>,
    pub extractor_version: Option<&'a str>,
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
    pub retrieved_at: Timestamp,
    pub retrieved_from: String,
    pub acquired_on_device: String,
    pub revision: Option<String>,
    pub original_blob: BlobId,
    pub text_blob: Option<BlobId>,
    pub extractor_version: Option<String>,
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

pub fn add_source(conn: &Connection, source: &NewSource<'_>) -> StoreResult<()> {
    let (status, name, redistribution, quotation, attribution, share_alike) =
        license_columns(source.license);
    conn.execute(
        "INSERT INTO source (id, origin_id, locator, kind, type, publisher_id, license_status,
                             license_name, license_allows_redistribution, license_allows_quotation,
                             license_requires_attribution, license_requires_share_alike,
                             license_text_ref)
         VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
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
        ],
    )?;
    Ok(())
}

/// Establishes the license of a source later, for example once its terms were read. An unknown
/// license is never replaced by an assumed one: callers pass what the source states.
pub fn set_license(
    conn: &Connection,
    id: SourceId,
    license: &LicenseStatus,
    text_ref: Option<&str>,
) -> StoreResult<()> {
    let (status, name, redistribution, quotation, attribution, share_alike) =
        license_columns(license);
    let changed = conn.execute(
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

pub fn source(conn: &Connection, id: SourceId) -> StoreResult<StoredSource> {
    conn.query_row(
        "SELECT locator, kind, type, publisher_id, license_status, license_name,
                license_allows_redistribution, license_allows_quotation,
                license_requires_attribution, license_requires_share_alike, license_text_ref
         FROM source WHERE id = ?1",
        [id.to_string()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                license_from(row, 4),
                row.get::<_, Option<String>>(10)?,
            ))
        },
    )
    .optional()?
    .ok_or_else(|| not_found("source", id))
    .and_then(
        |(locator, kind, ty, publisher_id, license, license_text_ref)| {
            Ok(StoredSource {
                id,
                locator,
                kind: parse_enum("source kind", &kind)?,
                ty: parse_enum("source type", &ty)?,
                publisher_id,
                license: license?,
                license_text_ref,
            })
        },
    )
}

/// The source with this locator (after normalisation), the smallest id when several share it.
pub fn find_source_by_locator(conn: &Connection, locator: &str) -> StoreResult<Option<SourceId>> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM source WHERE locator = ?1 ORDER BY id LIMIT 1",
            [normalize_locator(locator)],
            |row| row.get(0),
        )
        .optional()?;
    found
        .map(|id| uuid("source id", &id).map(SourceId::from_uuid))
        .transpose()
}

/// Records a blob row, or checks that the existing row for this hash has the same size.
fn ensure_blob(conn: &Connection, blob: &StoredBlob) -> StoreResult<()> {
    let size = i64::try_from(blob.size).map_err(|_| invalid("blob size", "too large"))?;
    let known: Option<i64> = conn
        .query_row(
            "SELECT size FROM blob WHERE sha256 = ?1",
            [blob.hash.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    match known {
        Some(known) if known != size => Err(invalid(
            "blob size",
            format!("{} is stored with {known} bytes, not {size}", blob.hash),
        )),
        Some(_) => Ok(()),
        None => {
            conn.execute(
                "INSERT INTO blob (sha256, size) VALUES (?1, ?2)",
                params![blob.hash.as_str(), size],
            )?;
            Ok(())
        }
    }
}

/// Adds the archived bytes of a source as a version. The same bytes under the same source are
/// the version that exists already; identical bytes under another source are another version
/// that shares the blob row.
pub fn add_source_version(
    conn: &Connection,
    version: &NewSourceVersion<'_>,
) -> StoreResult<AddedVersion> {
    let source = version.source_id.to_string();
    let source_type: Option<String> = conn
        .query_row("SELECT type FROM source WHERE id = ?1", [&source], |row| {
            row.get(0)
        })
        .optional()?;
    let Some(source_type) = source_type else {
        return Err(not_found("source", source));
    };
    if source_type == "repository"
        && version
            .revision
            .is_none_or(|revision| revision.trim().is_empty())
    {
        return Err(invalid(
            "revision",
            "a repository source version needs its exact revision",
        ));
    }
    let id = SourceVersionId::derive(&version.source_id, &version.original.hash);
    if exists(
        conn,
        "SELECT 1 FROM removed_content WHERE id = ?1 AND kind = 'source_version'",
        &[&id.to_string()],
    )? {
        return Err(StoreError::Removed {
            what: "source version",
            id: id.to_string(),
        });
    }
    if exists(
        conn,
        "SELECT 1 FROM source_version WHERE id = ?1",
        &[&id.to_string()],
    )? {
        return Ok(AddedVersion { id, created: false });
    }
    ensure_blob(conn, &version.original)?;
    if let Some(text) = &version.text {
        ensure_blob(conn, text)?;
    }
    conn.execute(
        "INSERT INTO source_version (id, source_id, archive_hash, retrieved_at, retrieved_from,
                                     acquired_on_device, revision, original_blob, text_blob,
                                     extractor_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?3, ?8, ?9)",
        params![
            id.to_string(),
            source,
            version.original.hash.as_str(),
            time::to_text(version.retrieved_at),
            version.retrieved_from,
            version.acquired_on_device,
            version.revision,
            version.text.as_ref().map(|text| text.hash.as_str()),
            version.extractor_version,
        ],
    )?;
    Ok(AddedVersion { id, created: true })
}

const VERSION_COLUMNS: &str = "id, source_id, archive_hash, retrieved_at, retrieved_from,
     acquired_on_device, revision, original_blob, text_blob, extractor_version";

fn version_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<StoredSourceVersion>> {
    let id: String = row.get(0)?;
    let source: String = row.get(1)?;
    let archive_hash: String = row.get(2)?;
    let retrieved_at: String = row.get(3)?;
    let original: String = row.get(7)?;
    let text: Option<String> = row.get(8)?;
    let build = || -> StoreResult<StoredSourceVersion> {
        Ok(StoredSourceVersion {
            id: SourceVersionId::from_uuid(uuid("source version id", &id)?),
            source_id: SourceId::from_uuid(uuid("source id", &source)?),
            archive_hash: blob_id(&archive_hash)?,
            retrieved_at: timestamp("retrieved_at", &retrieved_at)?,
            retrieved_from: row.get(4)?,
            acquired_on_device: row.get(5)?,
            revision: row.get(6)?,
            original_blob: blob_id(&original)?,
            text_blob: text.as_deref().map(blob_id).transpose()?,
            extractor_version: row.get(9)?,
        })
    };
    Ok(build())
}

fn blob_id(text: &str) -> StoreResult<BlobId> {
    BlobId::parse(text).map_err(StoreError::from)
}

pub fn source_version(conn: &Connection, id: SourceVersionId) -> StoreResult<StoredSourceVersion> {
    conn.query_row(
        &format!("SELECT {VERSION_COLUMNS} FROM source_version WHERE id = ?1"),
        [id.to_string()],
        version_from,
    )
    .optional()?
    .ok_or_else(|| not_found("source version", id))?
}

/// Every version of a source, oldest retrieval first.
pub fn versions_of(conn: &Connection, source: SourceId) -> StoreResult<Vec<StoredSourceVersion>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {VERSION_COLUMNS} FROM source_version WHERE source_id = ?1
         ORDER BY retrieved_at, id"
    ))?;
    let rows = stmt.query_map([source.to_string()], version_from)?;
    rows.map(|row| row?).collect()
}
