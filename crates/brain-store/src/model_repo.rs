//! Recorded model outputs with the identity of the model that gave them (FR-043, FR-083). They
//! are written once and only read again; an output goes with the content it was made from (FR-061).

use std::collections::BTreeSet;

use brain_core::actor::Actor;
use brain_core::ids::{derive_model_record_input_id, BlobId, PageVersionId, SourceVersionId};
use brain_core::model_identity::ModelIdentity;
use brain_core::ports::Timestamp;
use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use crate::codec::{actor_columns, actor_from, exists, from_json, timestamp, to_json, uuid};
use crate::db::Query;
use crate::error::{not_found, StoreError, StoreResult};
use crate::history_removal::{removal_marker, resolve, Reference, RemovalTarget, RemovedKind};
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
    /// The content whose text the model was given; the output goes when one of them is removed.
    pub made_from: BTreeSet<RemovalTarget>,
    pub output: String,
    pub at: Timestamp,
}

/// Refused when content the output was made from was removed while the model worked.
pub fn add_model_record(tx: &mut CrdtTransaction<'_>, record: &ModelRecord) -> StoreResult<()> {
    for content in &record.made_from {
        let id = content.id().to_string();
        if let Reference::Removed(_) = resolve(tx, content.kind(), &id)? {
            return Err(StoreError::Removed {
                what: "content given to the model",
                id,
            });
        }
    }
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
    add_inputs(tx, record.id, &record.made_from)
}

/// Names more content that the output of `record` holds something of, such as the claim it became,
/// which exists only after the call. Content it names already is left as it is. Refused when the
/// output was removed meanwhile: what the caller made from it must not stay.
pub fn add_model_record_inputs(
    tx: &mut CrdtTransaction<'_>,
    record: Uuid,
    contents: &BTreeSet<RemovalTarget>,
) -> StoreResult<()> {
    let known = model_record(tx, record)?.made_from;
    add_inputs(tx, record, contents.difference(&known))
}

fn add_inputs<'a>(
    tx: &mut CrdtTransaction<'_>,
    record: Uuid,
    contents: impl IntoIterator<Item = &'a RemovalTarget>,
) -> StoreResult<()> {
    let record_id = record.to_string();
    for content in contents {
        let content_id = content.id().to_string();
        tx.execute(
            "INSERT INTO model_record_input (id, model_record_id, kind, content_id)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                derive_model_record_input_id(&record_id, &content_id).to_string(),
                record_id,
                content.kind().as_str(),
                content_id,
            ],
        )?;
    }
    Ok(())
}

/// The content the model was given for the record `id`.
fn made_from(db: &mut impl Query, id: &str) -> StoreResult<BTreeSet<RemovalTarget>> {
    let rows: Vec<(String, String)> = db.query_map(
        "SELECT kind, content_id FROM model_record_input WHERE model_record_id = ?1",
        &[&id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    rows.into_iter()
        .map(|(kind, content)| {
            let content = uuid("model input", &content)?;
            match kind.as_str() {
                "source_version" => Ok(RemovalTarget::SourceVersion(SourceVersionId::from_uuid(
                    content,
                ))),
                "claim_revision" => Ok(RemovalTarget::ClaimRevision(content)),
                "page_version" => Ok(RemovalTarget::PageVersion(PageVersionId::from_uuid(
                    content,
                ))),
                _ => Err(StoreError::Corrupt {
                    field: "model input kind",
                    reason: kind,
                }),
            }
        })
        .collect()
}

/// A record without its output is an error: a replay must not take it for an empty answer.
pub fn model_record(db: &mut impl Query, id: Uuid) -> StoreResult<ModelRecord> {
    let id_text = id.to_string();
    if removal_marker(db, &id_text)?.is_some_and(|m| m.kind == RemovedKind::ModelRecord.as_str()) {
        return Err(StoreError::Removed {
            what: "model record",
            id: id_text,
        });
    }
    let made_from = made_from(db, &id_text)?;
    db.query_row(
        "SELECT r.actor_kind, r.actor_ref, r.actor_level, r.purpose, r.settings,
                r.input_fingerprint, r.output, r.at, m.name, m.version, m.adapter_name,
                m.adapter_version, m.weights_fingerprint, m.settings_hash
         FROM model_record r JOIN model_identity m ON m.id = r.model_identity_id
         WHERE r.id = ?1",
        &[&id_text],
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
            made_from,
            output,
            at: timestamp("model record time", &at)?,
        })
    })
    .ok_or_else(|| not_found("model record", id))?
}
