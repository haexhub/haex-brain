//! Retrieval without a model (research R10): a device-local FTS5 index over the live claims, and
//! the structured lookup by subject and property.
//!
//! `claim_fts_no_sync` is a rebuildable cache of the synchronised claims. A virtual table cannot
//! carry a foreign key, so every write here first checks `vault_device_uuid` against
//! `known_devices`. Results come back in a fixed order (rank, then claim id), so identical
//! inputs give identical output (FR-042).

use std::collections::BTreeMap;

use brain_core::claim::{Atom, Measure, StructuredValue, Value};
use brain_core::ids::ClaimId;
use brain_core::intake::Content;
use brain_core::ports::Timestamp;
use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use crate::codec::{require_device, timestamp, uuid};
use crate::db::Query;
use crate::error::{not_found, StoreResult};
use crate::wiki_repo::{current_revision, TRASHED};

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

fn insert_entry(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    claim: ClaimId,
    text: &str,
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO claim_fts_no_sync (claim_id, vault_device_uuid, text) VALUES (?1, ?2, ?3)",
        params![claim.to_string(), device, text],
    )?;
    Ok(())
}

/// Rebuilds the index of `device` from the live claims and returns how many it holds. Entries of
/// other devices are not touched; repeating it gives the same index. Runs in the caller's
/// transaction, so the index is never seen half rebuilt.
pub fn rebuild(tx: &mut CrdtTransaction<'_>, device: &str) -> StoreResult<usize> {
    require_device(tx, device)?;
    tx.execute(
        "DELETE FROM claim_fts_no_sync WHERE vault_device_uuid = ?1",
        &[&device],
    )?;
    let ids = tx.query_map(
        &format!("SELECT id FROM claim WHERE status IN {LIVE} ORDER BY id"),
        &[],
        |row| row.get::<_, String>(0),
    )?;
    let mut indexed = 0;
    for id in ids {
        let claim = ClaimId::from_uuid(uuid("claim id", &id)?);
        if let Some(text) = index_text(tx, claim)? {
            insert_entry(tx, device, claim, &text)?;
            indexed += 1;
        }
    }
    Ok(indexed)
}

/// Brings the entry of one claim up to date: replaced while the claim is live, dropped
/// otherwise.
pub fn reindex_claim(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    claim: ClaimId,
) -> StoreResult<()> {
    require_device(tx, device)?;
    let text = index_text(tx, claim)?;
    tx.execute(
        "DELETE FROM claim_fts_no_sync WHERE claim_id = ?1 AND vault_device_uuid = ?2",
        params![claim.to_string(), device],
    )?;
    if let Some(text) = text {
        insert_entry(tx, device, claim, &text)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct FtsHit {
    pub claim_id: ClaimId,
    /// FTS5 rank (bm25); lower is better.
    pub rank: f64,
}

/// FTS5 syntax in user text would be read as operators. Every word is quoted as a phrase and all
/// words must match.
pub(crate) fn match_expression(query: &str) -> Option<String> {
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
        // A synced retirement can arrive before this device rebuilds its index, and a claim rests
        // while its page is in the trash (FR-116).
        &format!(
            "SELECT claim_id, rank FROM claim_fts_no_sync
         JOIN claim c ON c.id = claim_id
         WHERE claim_fts_no_sync MATCH ?1 AND vault_device_uuid = ?2 AND c.status IN {LIVE}
           AND c.page_id NOT IN {TRASHED}
         ORDER BY rank, claim_id LIMIT ?3"
        ),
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
    // Every revision no other names as its parent, of the live claims that have a revision
    // matching the lookup: the current revision of a claim is the newest of its leaves by decoded
    // time (the text of a time orders by date only while the year has four digits), so it is
    // picked here and tested against the lookup afterwards.
    let leaves = db.query_map(
        &format!(
            "SELECT r.claim_id, r.id, r.at, s.subject_key, s.property_key
             FROM claim_revision r
             JOIN claim c ON c.id = r.claim_id
             LEFT JOIN structured_value s ON s.claim_revision_id = r.id
             WHERE c.status IN {LIVE} AND c.page_id NOT IN {TRASHED}
               AND NOT EXISTS (
                   SELECT 1 FROM claim_revision child WHERE child.parent_revision_id = r.id)
               AND r.claim_id IN (
                   SELECT m.claim_id FROM claim_revision m
                   JOIN structured_value ms ON ms.claim_revision_id = m.id
                   WHERE ms.subject_key = ?1 AND (?2 IS NULL OR ms.property_key = ?2))"
        ),
        params![lookup_key(subject), property.map(lookup_key)],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        },
    )?;
    let (subject_key, property_key) = (lookup_key(subject), property.map(lookup_key));
    let mut newest: BTreeMap<Uuid, (Timestamp, Uuid, bool)> = BTreeMap::new();
    for (claim, revision, at, subject, property) in leaves {
        let (claim, revision) = (uuid("claim id", &claim)?, uuid("revision id", &revision)?);
        let at = timestamp("revision time", &at)?;
        let matches = subject.as_deref() == Some(subject_key.as_str())
            && property_key
                .as_deref()
                .is_none_or(|key| property.as_deref() == Some(key));
        let entry = newest.entry(claim).or_insert((at, revision, matches));
        if (at, revision) > (entry.0, entry.1) {
            *entry = (at, revision, matches);
        }
    }
    Ok(newest
        .into_iter()
        .filter(|(_, (_, _, matches))| *matches)
        .map(|(claim, (_, revision, _))| StructuredHit {
            claim_id: ClaimId::from_uuid(claim),
            revision_id: revision,
        })
        .collect())
}
