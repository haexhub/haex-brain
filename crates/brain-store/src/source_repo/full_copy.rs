//! Full copies the user asked for (FR-096): the original file of a version and the extracted
//! texts that differ from it, each named by the hash of a blob whose bytes live behind
//! `BlobPort`. A full copy is made only while the source asks for one; a repository version has
//! none, because its commit can be fetched again.

use brain_core::ids::{
    derive_full_copy_extraction_id, derive_full_copy_id, BlobId, SourceExtractionId,
    SourceVersionId,
};
use brain_core::ports::Timestamp;
use rusqlite::{params, Connection, OptionalExtension};

use super::{blob_id, source_version, StoredBlob};
use crate::codec::{timestamp, uuid, with_savepoint};
use crate::error::{invalid, StoreResult};
use crate::time;

#[derive(Debug, Clone)]
pub struct NewFullCopy<'a> {
    pub source_version: SourceVersionId,
    /// The original bytes; their hash is the version's archive hash.
    pub original: &'a StoredBlob,
    /// The extracted texts that differ from the original, each with its extraction.
    pub texts: &'a [(SourceExtractionId, StoredBlob)],
    pub requested_at: Timestamp,
    pub made_on_device: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFullCopy {
    pub source_version: SourceVersionId,
    pub original: BlobId,
    /// By extraction id.
    pub texts: Vec<(SourceExtractionId, BlobId)>,
    pub requested_at: Timestamp,
    pub made_on_device: String,
}

/// Records the files of a full copy in one step. Refused unless the version's source asks for a
/// full copy, and for a repository version. Recording it again adds texts of new extractions and
/// leaves the rest as it is.
pub fn add_full_copy(conn: &Connection, copy: &NewFullCopy<'_>) -> StoreResult<()> {
    let version = source_version(conn, copy.source_version)?;
    let (keep, source_type): (bool, String) = conn.query_row(
        "SELECT keep_full_copy, type FROM source WHERE id = ?1",
        [version.source_id.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if !keep {
        return Err(invalid(
            "full copy",
            "a full copy is kept only when the user asks for one",
        ));
    }
    if source_type == "repository" {
        return Err(invalid(
            "full copy",
            "a repository version has none, its commit can be fetched again",
        ));
    }
    let id = copy.source_version.to_string();
    with_savepoint(conn, || {
        ensure_blob(conn, copy.original)?;
        conn.execute(
            "INSERT INTO full_copy (id, source_version_id, original_blob, requested_at,
                                    made_on_device)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (source_version_id) DO NOTHING",
            params![
                derive_full_copy_id(copy.source_version).to_string(),
                id,
                copy.original.hash.as_str(),
                time::to_text(copy.requested_at),
                copy.made_on_device,
            ],
        )?;
        for (extraction, text) in copy.texts {
            ensure_blob(conn, text)?;
            conn.execute(
                "INSERT INTO full_copy_extraction (id, source_version_id, source_extraction_id,
                                                   text_blob)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (source_version_id, source_extraction_id) DO NOTHING",
                params![
                    derive_full_copy_extraction_id(copy.source_version, *extraction).to_string(),
                    id,
                    extraction.to_string(),
                    text.hash.as_str()
                ],
            )?;
        }
        Ok(())
    })
}

/// Records a blob row, or checks that the existing row for this hash has the same size.
fn ensure_blob(conn: &Connection, blob: &StoredBlob) -> StoreResult<()> {
    let size = i64::try_from(blob.size).map_err(|_| invalid("blob size", "too large"))?;
    conn.execute(
        "INSERT INTO blob (sha256, size) VALUES (?1, ?2) ON CONFLICT (sha256) DO NOTHING",
        params![blob.hash.as_str(), size],
    )?;
    let stored: i64 = conn.query_row(
        "SELECT size FROM blob WHERE sha256 = ?1",
        [blob.hash.as_str()],
        |row| row.get(0),
    )?;
    if stored != size {
        return Err(invalid(
            "blob size",
            format!("{} is stored with size {stored}, not {size}", blob.hash),
        ));
    }
    Ok(())
}

/// The full copy of a version, if one was made.
pub fn full_copy(
    conn: &Connection,
    version: SourceVersionId,
) -> StoreResult<Option<StoredFullCopy>> {
    let id = version.to_string();
    let Some((original, requested_at, made_on_device)) = conn
        .query_row(
            "SELECT original_blob, requested_at, made_on_device FROM full_copy
             WHERE source_version_id = ?1",
            [&id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get(2)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT source_extraction_id, text_blob FROM full_copy_extraction
         WHERE source_version_id = ?1 ORDER BY source_extraction_id",
    )?;
    let texts = stmt
        .query_map([&id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .map(|row| {
            let (extraction, text) = row?;
            Ok((
                SourceExtractionId::from_uuid(uuid("source extraction id", &extraction)?),
                blob_id(&text)?,
            ))
        })
        .collect::<StoreResult<Vec<_>>>()?;
    Ok(Some(StoredFullCopy {
        source_version: version,
        original: blob_id(&original)?,
        texts,
        requested_at: timestamp("requested_at", &requested_at)?,
        made_on_device,
    }))
}
