//! Permanent removal of history (FR-061).

use brain_core::ports::Timestamp;
use rusqlite::{Connection, OptionalExtension};

use crate::codec::timestamp;
use crate::error::StoreResult;

/// The record that content was permanently removed. References to the content read as "removed".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedMarker {
    pub id: String,
    pub kind: String,
    pub removed_at: Timestamp,
    pub reason: String,
}

/// The removal record of `id`, if the content was removed.
pub fn removal_marker(conn: &Connection, id: &str) -> StoreResult<Option<RemovedMarker>> {
    let row = conn
        .query_row(
            "SELECT kind, removed_at, reason FROM removed_content WHERE id = ?1",
            [id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    row.map(|(kind, removed_at, reason)| {
        Ok(RemovedMarker {
            id: id.to_owned(),
            kind,
            removed_at: timestamp("removed_at", &removed_at)?,
            reason,
        })
    })
    .transpose()
}
