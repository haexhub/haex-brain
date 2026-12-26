//! Recorded model outputs with the identity of the model that gave them (FR-043, FR-083). They
//! are written once and only read again.

use brain_core::actor::Actor;
use brain_core::ids::BlobId;
use brain_core::model_identity::ModelIdentity;
use brain_core::ports::Timestamp;
use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use crate::codec::{actor_columns, actor_from, exists, from_json, timestamp, to_json};
use crate::db::Query;
use crate::error::{not_found, StoreError, StoreResult};
use crate::time;

/// One answered model call.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRecord {
    pub id: Uuid,
    /// For whom the model was called.
    pub actor: Actor,
    /// What the output was asked for, such as reading a text into structure.
    pub purpose: String,
    pub identity: ModelIdentity,
    /// The settings of the call that affect the output.
    pub settings: serde_json::Value,
    /// The sha256 of everything the model was given.
    pub input_fingerprint: BlobId,
    pub output: String,
    pub at: Timestamp,
}

pub fn add_model_record(tx: &mut CrdtTransaction<'_>, record: &ModelRecord) -> StoreResult<()> {
    let identity = &record.identity;
    let identity_id = identity.id().to_string();
    if !exists(
        tx,
        "SELECT 1 FROM model_identity WHERE id = ?1",
        &[&identity_id],
    )? {
        tx.execute(
            "INSERT INTO model_identity (id, name, version, adapter_name, adapter_version,
                                         weights_fingerprint, settings_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                identity_id,
                identity.name,
                identity.version,
                identity.adapter_name,
                identity.adapter_version,
                identity.weights_fingerprint,
                identity.settings_hash,
            ],
        )?;
    }
    let (kind, reference, level) = actor_columns(&record.actor);
    tx.execute(
        "INSERT INTO model_record (id, actor_kind, actor_ref, actor_level, purpose,
                                   model_identity_id, settings, input_fingerprint, output, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            record.id.to_string(),
            kind,
            reference,
            level,
            record.purpose,
            identity_id,
            to_json(&record.settings),
            record.input_fingerprint.as_str(),
            record.output,
            time::to_text(record.at),
        ],
    )?;
    Ok(())
}

pub fn model_record(db: &mut impl Query, id: Uuid) -> StoreResult<ModelRecord> {
    db.query_row(
        "SELECT r.actor_kind, r.actor_ref, r.actor_level, r.purpose, r.settings,
                r.input_fingerprint, r.output, r.at, m.name, m.version, m.adapter_name,
                m.adapter_version, m.weights_fingerprint, m.settings_hash
         FROM model_record r JOIN model_identity m ON m.id = r.model_identity_id
         WHERE r.id = ?1",
        &[&id.to_string()],
        |row| {
            let actor: (String, Option<String>, Option<String>) =
                (row.get(0)?, row.get(1)?, row.get(2)?);
            let texts: [String; 5] = [
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
            ];
            let identity = ModelIdentity {
                name: row.get(8)?,
                version: row.get(9)?,
                adapter_name: row.get(10)?,
                adapter_version: row.get(11)?,
                weights_fingerprint: row.get(12)?,
                settings_hash: row.get(13)?,
            };
            Ok((actor, texts, identity))
        },
    )?
    .map(|((kind, reference, level), texts, identity)| {
        let [purpose, settings, fingerprint, output, at] = texts;
        Ok(ModelRecord {
            id,
            actor: actor_from(&kind, reference, level)?,
            purpose,
            identity,
            settings: from_json("model settings", &settings)?,
            input_fingerprint: BlobId::parse(&fingerprint).map_err(|error| {
                StoreError::Corrupt {
                    field: "input fingerprint",
                    reason: error.to_string(),
                }
            })?,
            output,
            at: timestamp("model record time", &at)?,
        })
    })
    .ok_or_else(|| not_found("model record", id))?
}
