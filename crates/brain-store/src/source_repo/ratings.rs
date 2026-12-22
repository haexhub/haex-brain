//! Rating history of a source and the chains of sources that repeat each other.

use brain_core::credibility::{RatedBy, Rating};
use brain_core::ids::{derive_relies_on_id, SourceId};
use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use crate::codec::{enum_text, from_json, parse_enum, timestamp, to_json, uuid};
use crate::db::Query;
use crate::error::StoreResult;
use crate::time;

/// Appends one rating to the history of a source (FR-009). Nothing is replaced.
pub fn add_rating(
    tx: &mut CrdtTransaction<'_>,
    id: Uuid,
    source: SourceId,
    rating: &Rating,
) -> StoreResult<()> {
    let (set_by, rule_id) = match &rating.set_by {
        RatedBy::Rule(rule) => ("rule", Some(rule.as_str())),
        RatedBy::User => ("user", None),
    };
    tx.execute(
        "INSERT INTO credibility_rating (id, source_id, level, reasons, set_by, rule_id, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id.to_string(),
            source.to_string(),
            enum_text(&rating.level),
            to_json(&rating.reasons),
            set_by,
            rule_id,
            time::to_text(rating.at),
        ],
    )?;
    Ok(())
}

/// The ratings of a source, oldest first.
pub fn ratings(db: &mut impl Query, source: SourceId) -> StoreResult<Vec<Rating>> {
    let rows = db.query_map(
        "SELECT level, reasons, set_by, rule_id, at FROM credibility_rating
         WHERE source_id = ?1 ORDER BY at, id",
        &[&source.to_string()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
            ))
        },
    )?;
    rows.into_iter()
        .map(|(level, reasons, set_by, rule_id, at)| {
            let set_by = match (set_by.as_str(), rule_id) {
                ("rule", Some(rule)) => RatedBy::Rule(rule),
                _ => RatedBy::User,
            };
            Ok(Rating {
                level: parse_enum("rating level", &level)?,
                at: timestamp("rating time", &at)?,
                set_by,
                reasons: from_json("rating reasons", &reasons)?,
            })
        })
        .collect()
}

/// Records that `source` relies on `primary`; recording it again changes nothing.
pub fn add_relies_on(
    tx: &mut CrdtTransaction<'_>,
    source: SourceId,
    primary: SourceId,
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO relies_on (id, source_id, primary_source_id) VALUES (?1, ?2, ?3)
         ON CONFLICT (source_id, primary_source_id) DO NOTHING",
        params![
            derive_relies_on_id(source, primary).to_string(),
            source.to_string(),
            primary.to_string(),
        ],
    )?;
    Ok(())
}

/// The sources `source` relies on, by id.
pub fn relies_on(db: &mut impl Query, source: SourceId) -> StoreResult<Vec<SourceId>> {
    db.query_map(
        "SELECT primary_source_id FROM relies_on WHERE source_id = ?1 ORDER BY primary_source_id",
        &[&source.to_string()],
        |row| row.get::<_, String>(0),
    )?
    .iter()
    .map(|id| Ok(SourceId::from_uuid(uuid("source id", id)?)))
    .collect()
}
