//! The fingerprints of the extracted texts of a version (FR-006, FR-097). Each extraction is
//! identified by its version, its repository file if any, and its fingerprint, so a re-extraction
//! under another extractor or normalizer version is another row; the text itself is not stored.

use brain_core::ids::{ExtractionFingerprint, RepositoryPath, SourceExtractionId, SourceVersionId};
use rusqlite::{params, Connection, Row};

use super::blob_id;
use crate::codec::{exists, uuid};
use crate::db::{Query, Raw};
use crate::error::{not_found, StoreError, StoreResult};

#[derive(Debug, Clone)]
pub struct NewExtraction<'a> {
    pub source_version: SourceVersionId,
    /// The file of a repository commit; `None` for any other source.
    pub path: Option<&'a RepositoryPath>,
    pub fingerprint: &'a ExtractionFingerprint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredExtraction {
    pub id: SourceExtractionId,
    pub source_version: SourceVersionId,
    pub path: Option<RepositoryPath>,
    pub fingerprint: ExtractionFingerprint,
}

/// Records an extraction of a stored version and returns its derived id. The same extraction
/// again is the row that exists already.
pub fn add_extraction(
    conn: &Connection,
    extraction: &NewExtraction<'_>,
) -> StoreResult<SourceExtractionId> {
    let version = extraction.source_version.to_string();
    if exists(
        &mut Raw(conn),
        "SELECT 1 FROM removed_content WHERE id = ?1 AND kind = 'source_version'",
        &[&version],
    )? {
        return Err(StoreError::Removed {
            what: "source version",
            id: version,
        });
    }
    if !exists(
        &mut Raw(conn),
        "SELECT 1 FROM source_version WHERE id = ?1",
        &[&version],
    )? {
        return Err(not_found("source version", version));
    }
    let id = SourceExtractionId::derive(
        &extraction.source_version,
        extraction.path,
        extraction.fingerprint,
    );
    let fingerprint = extraction.fingerprint;
    conn.execute(
        "INSERT INTO source_extraction (id, source_version_id, path, text_hash, extractor_version,
                                        normalizer_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (id) DO NOTHING",
        params![
            id.to_string(),
            version,
            extraction.path.map(RepositoryPath::as_str),
            fingerprint.text_hash().as_str(),
            fingerprint.extractor_version(),
            fingerprint.normalizer_version(),
        ],
    )?;
    Ok(id)
}

const COLUMNS: &str =
    "id, source_version_id, path, text_hash, extractor_version, normalizer_version";

pub fn extraction(db: &mut impl Query, id: SourceExtractionId) -> StoreResult<StoredExtraction> {
    db.query_row(
        &format!("SELECT {COLUMNS} FROM source_extraction WHERE id = ?1"),
        &[&id.to_string()],
        extraction_from,
    )?
    .ok_or_else(|| not_found("source extraction", id))?
}

/// Every extraction of a version, by repository file and then by id.
pub fn extractions_of(
    db: &mut impl Query,
    version: SourceVersionId,
) -> StoreResult<Vec<StoredExtraction>> {
    db.query_map(
        &format!(
            "SELECT {COLUMNS} FROM source_extraction WHERE source_version_id = ?1
             ORDER BY path, id"
        ),
        &[&version.to_string()],
        extraction_from,
    )?
    .into_iter()
    .collect()
}

fn extraction_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<StoredExtraction>> {
    let id: String = row.get(0)?;
    let version: String = row.get(1)?;
    let path: Option<String> = row.get(2)?;
    let text_hash: String = row.get(3)?;
    let extractor: String = row.get(4)?;
    let normalizer: String = row.get(5)?;
    Ok((|| {
        Ok(StoredExtraction {
            id: SourceExtractionId::from_uuid(uuid("source extraction id", &id)?),
            source_version: SourceVersionId::from_uuid(uuid("source version id", &version)?),
            path: path.as_deref().map(RepositoryPath::parse).transpose()?,
            fingerprint: ExtractionFingerprint::new(blob_id(&text_hash)?, &extractor, &normalizer)?,
        })
    })())
}
