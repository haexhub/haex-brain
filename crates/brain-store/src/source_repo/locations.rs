//! Which files this device holds. The table is device-local and the host's `BlobPort` adapter
//! keeps it current; the store only reads and writes the rows.

use brain_core::ids::BlobId;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::StoreResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobLocation {
    /// Relative to the brain folder.
    pub path: String,
    pub present: bool,
}

/// Records that `device` holds the file for `hash` at `path`, replacing an earlier record.
pub fn record_blob_location(
    conn: &Connection,
    device: &str,
    hash: &BlobId,
    path: &str,
) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO blob_location_no_sync (sha256, vault_device_uuid, path_under_brain_folder, present)
         VALUES (?1, ?2, ?3, 1)
         ON CONFLICT (sha256, vault_device_uuid)
         DO UPDATE SET path_under_brain_folder = excluded.path_under_brain_folder, present = 1",
        params![hash.as_str(), device, path],
    )?;
    Ok(())
}

/// Records that `device` no longer holds the file. Without a record nothing changes.
pub fn mark_blob_absent(conn: &Connection, device: &str, hash: &BlobId) -> StoreResult<()> {
    conn.execute(
        "UPDATE blob_location_no_sync SET present = 0 WHERE sha256 = ?1 AND vault_device_uuid = ?2",
        params![hash.as_str(), device],
    )?;
    Ok(())
}

pub fn blob_location(
    conn: &Connection,
    device: &str,
    hash: &BlobId,
) -> StoreResult<Option<BlobLocation>> {
    Ok(conn
        .query_row(
            "SELECT path_under_brain_folder, present FROM blob_location_no_sync
             WHERE sha256 = ?1 AND vault_device_uuid = ?2",
            params![hash.as_str(), device],
            |row| {
                Ok(BlobLocation {
                    path: row.get(0)?,
                    present: row.get(1)?,
                })
            },
        )
        .optional()?)
}
