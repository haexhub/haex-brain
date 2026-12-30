//! The check that no logical reference was left without its target.

use crate::db::Query;
use crate::error::StoreResult;

/// A logical reference whose target is neither stored nor recorded as removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DanglingReference {
    pub table: &'static str,
    pub column: &'static str,
    pub id: String,
}

const REFERENCES: [(&str, &str, &str); 7] = [
    ("quote", "source_extraction_id", "source_extraction"),
    ("claim_quote", "quote_id", "quote"),
    ("quote_check", "quote_id", "quote"),
    (
        "quote_check",
        "observed_source_version_id",
        "source_version",
    ),
    (
        "quote_check",
        "observed_source_extraction_id",
        "source_extraction",
    ),
    ("claim_revision", "parent_revision_id", "claim_revision"),
    ("page_version_parent", "parent_version_id", "page_version"),
];

/// Every logical reference (the ones the schema leaves without a foreign key) that points at
/// content that is neither there nor recorded as removed. Empty on a sound database.
pub fn dangling_references(db: &mut impl Query) -> StoreResult<Vec<DanglingReference>> {
    let mut found = Vec::new();
    for (table, column, target) in REFERENCES {
        let ids = db.query_map(
            &format!(
                "SELECT DISTINCT {column} FROM {table}
                 WHERE {column} IS NOT NULL
                   AND {column} NOT IN (SELECT id FROM {target})
                   AND {column} NOT IN (SELECT id FROM removed_content)
                 ORDER BY {column}"
            ),
            &[],
            |row| row.get::<_, String>(0),
        )?;
        found.extend(
            ids.into_iter()
                .map(|id| DanglingReference { table, column, id }),
        );
    }
    Ok(found)
}
