//! Retrieval without a model (research R10): a device-local FTS5 index over the live claims, and
//! the structured lookup by subject and property.
//!
//! `claim_fts_no_sync` is a rebuildable cache of the synchronised claims. A virtual table cannot
//! carry a foreign key, so every write here first checks `vault_device_uuid` against
//! `known_devices`. Results come back in a fixed order (rank, then claim id), so identical
//! inputs give identical output (FR-042).

use brain_core::claim::{Atom, Measure, StructuredValue, Value};
use brain_core::ids::ClaimId;
use brain_core::intake::Content;
use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::codec::{require_device, uuid, with_savepoint};
use crate::db::{Query, Raw};
use crate::error::{not_found, StoreResult};
use crate::wiki_repo::current_revision;

pub use crate::wiki_repo::lookup_key;

fn atom_words(atom: &Atom, words: &mut Vec<String>) {
    match atom {
        Atom::Term(text) | Atom::Surface(text) | Atom::Version(text) => words.push(text.clone()),
        Atom::Measure(measure) => measure_words(measure, words),
    }
}

fn measure_words(measure: &Measure, words: &mut Vec<String>) {
    words.push(measure.value.to_string());
    words.push(measure.unit.clone());
}

fn value_words(value: &Value, words: &mut Vec<String>) {
    match value {
        Value::Measure(measure) => measure_words(measure, words),
        Value::Term(text) | Value::Text(text) | Value::Expression(text) => words.push(text.clone()),
        Value::Date(date) => words.push(date.year.to_string()),
        Value::Order { other, .. } => atom_words(other, words),
        Value::Steps(steps) => words.extend(steps.iter().cloned()),
    }
}

/// The words of a structured claim that its index entry carries.
fn structured_text(value: &StructuredValue) -> String {
    let mut words = Vec::new();
    atom_words(&value.subject, &mut words);
    if let Some(property) = &value.property {
        atom_words(property, &mut words);
    }
    value_words(&value.value, &mut words);
    for atom in value.scope.iter().chain(&value.qualifiers) {
        atom_words(atom, &mut words);
    }
    words.join(" ")
}

const LIVE: &str = "('integrated', 'disagreeing')";

/// The text indexed for a claim, or `None` when it is not live (proposed or retired).
fn index_text(db: &mut impl Query, claim: ClaimId) -> StoreResult<Option<String>> {
    let status: String = db
        .query_row(
            "SELECT status FROM claim WHERE id = ?1",
            &[&claim.to_string()],
            |row| row.get(0),
        )?
        .ok_or_else(|| not_found("claim", claim))?;
    if !matches!(status.as_str(), "integrated" | "disagreeing") {
        return Ok(None);
    }
    Ok(
        current_revision(db, claim)?.map(|revision| match revision.content {
            Content::FreeText(text) => text,
            Content::Structured(value) => structured_text(&value),
        }),
    )
}

fn insert_entry(conn: &Connection, device: &str, claim: ClaimId, text: &str) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO claim_fts_no_sync (claim_id, vault_device_uuid, text) VALUES (?1, ?2, ?3)",
        params![claim.to_string(), device, text],
    )?;
    Ok(())
}

/// Rebuilds the index of `device` from the live claims and returns how many it holds. Entries of
/// other devices are not touched; repeating it gives the same index.
pub fn rebuild(conn: &mut Connection, device: &str) -> StoreResult<usize> {
    require_device(&mut Raw(conn), device)?;
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM claim_fts_no_sync WHERE vault_device_uuid = ?1",
        [device],
    )?;
    let ids = {
        let mut stmt = tx.prepare(&format!(
            "SELECT id FROM claim WHERE status IN {LIVE} ORDER BY id"
        ))?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut indexed = 0;
    for id in ids {
        let claim = ClaimId::from_uuid(uuid("claim id", &id)?);
        if let Some(text) = index_text(&mut Raw(&tx), claim)? {
            insert_entry(&tx, device, claim, &text)?;
            indexed += 1;
        }
    }
    tx.commit()?;
    Ok(indexed)
}

/// Brings the entry of one claim up to date: replaced while the claim is live, dropped
/// otherwise.
pub fn reindex_claim(conn: &Connection, device: &str, claim: ClaimId) -> StoreResult<()> {
    require_device(&mut Raw(conn), device)?;
    with_savepoint(conn, || {
        let text = index_text(&mut Raw(conn), claim)?;
        conn.execute(
            "DELETE FROM claim_fts_no_sync WHERE claim_id = ?1 AND vault_device_uuid = ?2",
            params![claim.to_string(), device],
        )?;
        if let Some(text) = text {
            insert_entry(conn, device, claim, &text)?;
        }
        Ok(())
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct FtsHit {
    pub claim_id: ClaimId,
    /// FTS5 rank (bm25); lower is better.
    pub rank: f64,
}

/// FTS5 syntax in user text would be read as operators. Every word is quoted as a phrase and all
/// words must match.
fn match_expression(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
        .filter(|phrase| phrase != "\"\"")
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Claims on `device` whose indexed text contains every word of `query`, best first, ties by
/// claim id. Text that has no word gives no hits.
pub fn search(
    db: &mut impl Query,
    device: &str,
    query: &str,
    limit: usize,
) -> StoreResult<Vec<FtsHit>> {
    let Some(expression) = match_expression(query) else {
        return Ok(Vec::new());
    };
    let rows = db.query_map(
        "SELECT claim_id, rank FROM claim_fts_no_sync
         WHERE claim_fts_no_sync MATCH ?1 AND vault_device_uuid = ?2
         ORDER BY rank, claim_id LIMIT ?3",
        params![expression, device, i64::try_from(limit).unwrap_or(i64::MAX)],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?)),
    )?;
    rows.into_iter()
        .map(|(id, rank)| {
            Ok(FtsHit {
                claim_id: ClaimId::from_uuid(uuid("claim id", &id)?),
                rank,
            })
        })
        .collect()
}

/// A structured claim whose current revision matches a lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuredHit {
    pub claim_id: ClaimId,
    pub revision_id: Uuid,
}

/// Live structured claims about `subject`, and about `property` when one is given (`None` means
/// any property), judged on the current revision. Ordered by claim id.
pub fn lookup_structured(
    db: &mut impl Query,
    subject: &Atom,
    property: Option<&Atom>,
) -> StoreResult<Vec<StructuredHit>> {
    let sql = format!(
        "WITH ranked_leaves AS (
             SELECT r.claim_id, r.id,
                    ROW_NUMBER() OVER (PARTITION BY r.claim_id ORDER BY r.at DESC, r.id DESC) AS rank
             FROM claim_revision r
             WHERE NOT EXISTS (
                 SELECT 1 FROM claim_revision child WHERE child.parent_revision_id = r.id)
         )
         SELECT r.claim_id, r.id
         FROM ranked_leaves r
         JOIN structured_value s ON s.claim_revision_id = r.id
         JOIN claim c ON c.id = r.claim_id
         WHERE r.rank = 1 AND s.subject_key = ?1 AND (?2 IS NULL OR s.property_key = ?2)
           AND c.status IN {LIVE}
         ORDER BY r.claim_id, r.id"
    );
    let rows = db.query_map(
        &sql,
        params![lookup_key(subject), property.map(lookup_key)],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    rows.into_iter()
        .map(|(claim, revision)| {
            Ok(StructuredHit {
                claim_id: ClaimId::from_uuid(uuid("claim id", &claim)?),
                revision_id: uuid("revision id", &revision)?,
            })
        })
        .collect()
}
