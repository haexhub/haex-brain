//! How values of `brain-core` are written to and read back from text columns. Enumerations use
//! their serde names, so the strings of the schema's CHECK constraints are the names the types
//! already have.

use brain_core::ports::Timestamp;
use rusqlite::{Connection, OptionalExtension, ToSql};
use serde::{de::DeserializeOwned, Serialize};
use uuid::Uuid;

use crate::error::{not_found, StoreError, StoreResult};
use crate::time;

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
