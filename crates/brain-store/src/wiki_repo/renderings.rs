//! The machine-made renderings of a claim revision: never evidence (FR-038), only text to read.

use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use crate::codec::uuid;
use crate::db::Query;
use crate::error::{StoreError, StoreResult};
use crate::history_removal::{resolve, Reference, RemovedKind};

#[derive(Debug, Clone)]
pub struct NewRendering<'a> {
    pub id: Uuid,
    pub revision_id: Uuid,
    pub text: &'a str,
    pub language: &'a str,
    /// The model record that produced it, once model records exist.
    pub model_record_id: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRendering {
    pub id: Uuid,
    pub revision_id: Uuid,
    pub text: String,
    pub language: String,
    /// Always true: a rendering is never evidence (FR-038).
    pub machine_made: bool,
    pub model_record_id: Option<String>,
}

/// Refused when the revision or the model output it was made from is removed: the caller may
/// still hold the removed text.
pub fn add_rendering(
    tx: &mut CrdtTransaction<'_>,
    rendering: &NewRendering<'_>,
) -> StoreResult<()> {
    let revision = rendering.revision_id.to_string();
    let made_from = [
        Some(("claim revision", RemovedKind::ClaimRevision, &*revision)),
        rendering
            .model_record_id
            .map(|record| ("model record", RemovedKind::ModelRecord, record)),
    ];
    for (what, kind, id) in made_from.into_iter().flatten() {
        if let Reference::Removed(_) = resolve(tx, kind, id)? {
            return Err(StoreError::Removed {
                what,
                id: id.to_owned(),
            });
        }
    }
    tx.execute(
        "INSERT INTO rendering (id, claim_revision_id, text, language, machine_made, model_record_id)
         VALUES (?1, ?2, ?3, ?4, 1, ?5)",
        params![
            rendering.id.to_string(),
            revision,
            rendering.text,
            rendering.language,
            rendering.model_record_id,
        ],
    )?;
    Ok(())
}

pub fn renderings(db: &mut impl Query, revision: Uuid) -> StoreResult<Vec<StoredRendering>> {
    let rows = db.query_map(
        "SELECT id, text, language, machine_made, model_record_id FROM rendering
         WHERE claim_revision_id = ?1 ORDER BY id",
        &[&revision.to_string()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        },
    )?;
    rows.into_iter()
        .map(|(id, text, language, machine_made, model_record_id)| {
            Ok(StoredRendering {
                id: uuid("rendering id", &id)?,
                revision_id: revision,
                text,
                language,
                machine_made,
                model_record_id,
            })
        })
        .collect()
}
