//! The stored versions with what each one holds, for an owner who decides what to remove
//! permanently (FR-061).

use brain_core::ids::{SourceId, SourceVersionId};
use brain_core::ports::Timestamp;
use rusqlite::Row;

use crate::codec::{timestamp, uuid};
use crate::db::Query;
use crate::error::{StoreError, StoreResult};

/// One stored version and what goes with it when it is removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionOverview {
    pub source_id: SourceId,
    pub locator: String,
    pub version: SourceVersionId,
    pub retrieved_at: Timestamp,
    /// The commit of a repository version.
    pub revision: Option<String>,
    pub quotes: u64,
    pub full_copy: bool,
}

/// Every stored version, by source address and then oldest retrieval first. A version or quote
/// that is recorded as removed is left out, also while its row is still there: a removal that
/// arrived by sync may not be applied yet.
pub fn version_overviews(db: &mut impl Query) -> StoreResult<Vec<VersionOverview>> {
    overviews(db, None)
}

/// The one of [`version_overviews`] for `version`; `None` when it is not stored or is recorded as
/// removed.
pub fn version_overview(
    db: &mut impl Query,
    version: SourceVersionId,
) -> StoreResult<Option<VersionOverview>> {
    Ok(overviews(db, Some(version))?.pop())
}

fn overviews(
    db: &mut impl Query,
    only: Option<SourceVersionId>,
) -> StoreResult<Vec<VersionOverview>> {
    db.query_map(
        "SELECT s.id, s.locator, v.id, v.retrieved_at, v.revision,
                (SELECT count(*) FROM quote q
                 JOIN source_extraction e ON e.id = q.source_extraction_id
                 WHERE e.source_version_id = v.id
                   AND q.id NOT IN (SELECT id FROM removed_content)),
                EXISTS (SELECT 1 FROM full_copy f WHERE f.source_version_id = v.id)
         FROM source_version v JOIN source s ON s.id = v.source_id
         WHERE v.id NOT IN (SELECT id FROM removed_content) AND (?1 IS NULL OR v.id = ?1)
         ORDER BY s.locator, s.id, v.retrieved_at, v.id",
        &[&only.map(|version| version.to_string())],
        overview_from,
    )?
    .into_iter()
    .collect()
}

fn overview_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<VersionOverview>> {
    let source: String = row.get(0)?;
    let locator = row.get(1)?;
    let version: String = row.get(2)?;
    let retrieved_at: String = row.get(3)?;
    let revision = row.get(4)?;
    let quotes: i64 = row.get(5)?;
    let full_copy = row.get(6)?;
    let build = || -> StoreResult<VersionOverview> {
        Ok(VersionOverview {
            source_id: SourceId::from_uuid(uuid("source id", &source)?),
            locator,
            version: SourceVersionId::from_uuid(uuid("source version id", &version)?),
            retrieved_at: timestamp("retrieved_at", &retrieved_at)?,
            revision,
            quotes: u64::try_from(quotes).map_err(|_| StoreError::Corrupt {
                field: "quotes",
                reason: "a count is negative".into(),
            })?,
            full_copy,
        })
    };
    Ok(build())
}
