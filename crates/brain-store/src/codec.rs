//! How values of `brain-core` are written to and read back from text columns. Enumerations use
//! their serde names, so the strings of the schema's CHECK constraints are the names the types
//! already have.

use brain_core::actor::Actor;
use brain_core::claim::{Atom, Measure, StructuredValue, Value};
use brain_core::ids::ModelIdentityId;
use brain_core::ports::Timestamp;
use rusqlite::{Connection, OptionalExtension, ToSql};
use serde::{de::DeserializeOwned, Serialize};
use uuid::Uuid;

use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;

#[cfg(test)]
#[path = "codec_tests.rs"]
mod codec_tests;

pub(crate) fn enum_text<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => text,
        other => unreachable!("enumerations serialize to a string, got {other:?}"),
    }
}

pub(crate) fn parse_enum<T: DeserializeOwned>(field: &'static str, text: &str) -> StoreResult<T> {
    serde_json::from_value(serde_json::Value::String(text.to_owned())).map_err(|e| {
        StoreError::Corrupt {
            field,
            reason: format!("{text:?}: {e}"),
        }
    })
}

pub(crate) fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("serializable values have a JSON form")
}

pub(crate) fn from_json<T: DeserializeOwned>(field: &'static str, text: &str) -> StoreResult<T> {
    serde_json::from_str(text).map_err(|e| StoreError::Corrupt {
        field,
        reason: e.to_string(),
    })
}

pub(crate) fn uuid(field: &'static str, text: &str) -> StoreResult<Uuid> {
    Uuid::parse_str(text).map_err(|e| StoreError::Corrupt {
        field,
        reason: format!("{text:?}: {e}"),
    })
}

pub(crate) fn timestamp(field: &'static str, text: &str) -> StoreResult<Timestamp> {
    time::from_text(text).ok_or_else(|| StoreError::Corrupt {
        field,
        reason: format!("{text:?} is not an ISO-8601 UTC time"),
    })
}

pub(crate) fn optional_timestamp(
    field: &'static str,
    text: Option<String>,
) -> StoreResult<Option<Timestamp>> {
    text.map(|text| timestamp(field, &text)).transpose()
}

pub(crate) fn exists(conn: &Connection, sql: &str, params: &[&dyn ToSql]) -> StoreResult<bool> {
    Ok(conn
        .query_row(sql, params, |_| Ok(()))
        .optional()?
        .is_some())
}

/// Device-local rows may only name a device the vault knows. Virtual tables cannot carry the
/// foreign key, and a report of an unknown device is a bug either way.
pub(crate) fn require_device(conn: &Connection, device: &str) -> StoreResult<()> {
    if exists(
        conn,
        "SELECT 1 FROM known_devices WHERE vault_device_uuid = ?1",
        &[&device],
    )? {
        Ok(())
    } else {
        Err(not_found("device", device))
    }
}

/// Runs related writes inside a savepoint, preserving any transaction owned by the caller.
pub(crate) fn with_savepoint<T>(
    conn: &Connection,
    operation: impl FnOnce() -> StoreResult<T>,
) -> StoreResult<T> {
    let caller_transaction = !conn.is_autocommit();
    conn.execute_batch("SAVEPOINT brain_store_atomic_write")?;
    match operation() {
        Ok(value) => match conn.execute_batch("RELEASE SAVEPOINT brain_store_atomic_write") {
            Ok(()) => Ok(value),
            Err(error) => Err(rollback_failed(conn, caller_transaction, error.into())),
        },
        Err(error) => Err(rollback_failed(conn, caller_transaction, error)),
    }
}

fn rollback_failed(conn: &Connection, caller_transaction: bool, error: StoreError) -> StoreError {
    // SQLite may already have rolled back the whole transaction, leaving no savepoint to undo.
    let rollback = conn.execute_batch(
        "ROLLBACK TO SAVEPOINT brain_store_atomic_write;
         RELEASE SAVEPOINT brain_store_atomic_write",
    );
    if rollback.is_ok() || conn.is_autocommit() {
        return error;
    }

    // If this savepoint opened the transaction, a full rollback is safe and leaves no writer
    // transaction behind when release or savepoint cleanup failed.
    if !caller_transaction && conn.execute_batch("ROLLBACK").is_ok() {
        return error;
    }

    StoreError::AtomicWriteRollback {
        operation: Box::new(error),
        rollback: rollback.expect_err("checked above"),
    }
}

pub(crate) fn validate_measure(measure: &Measure) -> StoreResult<()> {
    if !measure.value.is_finite()
        || measure
            .uncertainty
            .is_some_and(|uncertainty| !uncertainty.is_finite())
    {
        return Err(invalid(
            "measurement",
            "value and uncertainty must be finite",
        ));
    }
    Ok(())
}

fn validate_atom(atom: &Atom) -> StoreResult<()> {
    if let Atom::Measure(measure) = atom {
        validate_measure(measure)?;
    }
    Ok(())
}

pub(crate) fn validate_structured(value: &StructuredValue) -> StoreResult<()> {
    validate_atom(&value.subject)?;
    if let Some(property) = &value.property {
        validate_atom(property)?;
    }
    match &value.value {
        Value::Measure(measure) => validate_measure(measure)?,
        Value::Order { other, .. } => validate_atom(other)?,
        _ => {}
    }
    for atom in value.scope.iter().chain(&value.qualifiers) {
        validate_atom(atom)?;
    }
    Ok(())
}

/// An actor as the `actor_kind`, `actor_ref` and `actor_level` columns of a proposal.
pub(crate) fn actor_columns(actor: &Actor) -> (&'static str, Option<String>, Option<String>) {
    match actor {
        Actor::User => ("user", None, None),
        Actor::Assistant { model_identity_id } => {
            ("assistant", Some(model_identity_id.to_string()), None)
        }
        Actor::Agent { name, level } => ("agent", Some(name.clone()), Some(enum_text(level))),
    }
}

/// The actor of [`actor_columns`] back from its columns.
pub(crate) fn actor_from(
    kind: &str,
    reference: Option<String>,
    level: Option<String>,
) -> StoreResult<Actor> {
    Ok(match (kind, reference, level) {
        ("user", None, None) => Actor::User,
        ("assistant", Some(id), None) => Actor::Assistant {
            model_identity_id: ModelIdentityId::from_uuid(uuid("model identity id", &id)?),
        },
        ("agent", Some(name), Some(level)) => Actor::Agent {
            name,
            level: parse_enum("actor level", &level)?,
        },
        (kind, ..) => {
            return Err(StoreError::Corrupt {
                field: "proposal actor",
                reason: kind.to_owned(),
            })
        }
    })
}
