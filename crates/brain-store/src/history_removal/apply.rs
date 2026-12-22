//! Carrying a removal out on this device (FR-061): delete the local file of each removed hash,
//! clear this device's location row and update its report.

use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_core::ports::{BlobPort, ClockPort, Timestamp};
use haex_crdt::CrdtTransaction;
use rusqlite::params;

use crate::archive_report::mark_reported_absent;
use crate::codec::{exists, require_device};
use crate::error::{StoreError, StoreResult};

/// What applying removals did on this device, per full-copy file hash.
#[derive(Debug, Default, PartialEq)]
pub struct ApplyReport {
    /// The file was here and is deleted now.
    pub deleted: Vec<BlobId>,
    /// This device had no file: only the location row and the report were brought up to date.
    pub recorded_only: Vec<BlobId>,
    /// A full copy of a live source version still holds these bytes, so the file stays.
    pub kept: Vec<BlobId>,
    /// The file could not be deleted; its location row stays so that the next run retries.
    pub failed: Vec<(BlobId, PortError)>,
}

/// Applies every removal recorded in `removed_content_blob` to this device. Safe to run at every
/// start and after every synchronisation: a hash that is already handled changes nothing, and a
/// device that never held the file only records the removal.
pub fn apply_pending_removals(
    tx: &mut CrdtTransaction<'_>,
    blobs: &dyn BlobPort,
    device: &str,
    clock: &dyn ClockPort,
) -> StoreResult<ApplyReport> {
    require_device(tx, device)?;
    let hashes = tx
        .query_map(
            "SELECT DISTINCT sha256 FROM removed_content_blob ORDER BY sha256",
            &[],
            |row| row.get::<_, String>(0),
        )?
        .iter()
        .map(|hash| BlobId::parse(hash).map_err(StoreError::from))
        .collect::<StoreResult<Vec<_>>>()?;
    apply_hashes(tx, blobs, device, clock.now(), &hashes)
}

pub(super) fn apply_hashes(
    tx: &mut CrdtTransaction<'_>,
    blobs: &dyn BlobPort,
    device: &str,
    at: Timestamp,
    hashes: &[BlobId],
) -> StoreResult<ApplyReport> {
    let mut report = ApplyReport::default();
    let mut seen: Vec<&BlobId> = Vec::new();
    for hash in hashes {
        if seen.contains(&hash) {
            continue;
        }
        seen.push(hash);
        let held = exists(
            tx,
            "SELECT 1 FROM full_copy WHERE original_blob = ?1
             UNION ALL SELECT 1 FROM full_copy_extraction WHERE text_blob = ?1",
            &[&hash.as_str()],
        )?;
        if held {
            report.kept.push(hash.clone());
            continue;
        }
        let deleted = match remove_file(blobs, hash) {
            Ok(deleted) => deleted,
            Err(error) => {
                report.failed.push((hash.clone(), error));
                continue;
            }
        };
        tx.execute(
            "DELETE FROM blob_location_no_sync WHERE sha256 = ?1 AND vault_device_uuid = ?2",
            params![hash.as_str(), device],
        )?;
        mark_reported_absent(tx, device, hash, at)?;
        if deleted {
            report.deleted.push(hash.clone());
        } else {
            report.recorded_only.push(hash.clone());
        }
    }
    Ok(report)
}

/// Deletes the file if this device has it; returns whether it did.
fn remove_file(blobs: &dyn BlobPort, hash: &BlobId) -> Result<bool, PortError> {
    if !blobs.exists(hash)? {
        return Ok(false);
    }
    blobs.delete(hash)?;
    Ok(true)
}
