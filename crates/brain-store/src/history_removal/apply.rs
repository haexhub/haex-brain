//! Carrying a removal out on this device (FR-061): delete the local file of each removed hash,
//! clear this device's location row and update its report.

use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_core::ports::{BlobPort, ClockPort, Timestamp};
use haex_crdt::CrdtTransaction;
use rusqlite::params;

use super::late::remove_late_rows;
use crate::archive_report::record_reported_absent;
use crate::codec::{exists, require_device};
use crate::db::{Query, Transactions};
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
/// device that never held the file only records the removal. Rows that arrived behind the removal
/// of their content are removed first, so their files are among those deleted.
pub fn apply_pending_removals(
    db: &impl Transactions,
    blobs: &dyn BlobPort,
    device: &str,
    clock: &dyn ClockPort,
) -> StoreResult<ApplyReport> {
    db.read(|read| require_device(read, device))?;
    remove_late_rows(db)?;
    let rows = db.read(|read| {
        read.query_map(
            "SELECT DISTINCT removed.sha256,
                    EXISTS (SELECT 1 FROM archive_location_report report
                            WHERE report.sha256 = removed.sha256
                              AND report.vault_device_uuid = ?1 AND report.present = 0),
                    EXISTS (SELECT 1 FROM blob_location_no_sync location
                            WHERE location.sha256 = removed.sha256
                              AND location.vault_device_uuid = ?1)
             FROM removed_content_blob removed ORDER BY removed.sha256",
            &[&device],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            },
        )
    })?;
    let hashes = rows
        .into_iter()
        .map(|(hash, reported_absent, has_location)| {
            Ok((
                BlobId::parse(&hash).map_err(StoreError::from)?,
                reported_absent,
                has_location,
            ))
        })
        .collect::<StoreResult<Vec<_>>>()?;

    let mut report = ApplyReport::default();
    let pending = hashes
        .into_iter()
        .filter_map(|(hash, reported_absent, has_location)| {
            if reported_absent && !has_location && matches!(blobs.exists(&hash), Ok(false)) {
                None
            } else {
                Some(hash)
            }
        })
        .collect::<Vec<_>>();
    for batch in pending.chunks(128) {
        let applied = db.write(|tx| apply_hash_batch(tx, blobs, device, clock.now(), batch))?;
        report.append(applied);
    }
    Ok(report)
}

pub(super) fn apply_hashes(
    db: &impl Transactions,
    blobs: &dyn BlobPort,
    device: &str,
    at: Timestamp,
    hashes: &[BlobId],
) -> StoreResult<ApplyReport> {
    let mut report = ApplyReport::default();
    for batch in hashes.chunks(128) {
        let applied = db.write(|tx| apply_hash_batch(tx, blobs, device, at, batch))?;
        report.append(applied);
    }
    Ok(report)
}

fn apply_hash_batch(
    tx: &mut CrdtTransaction<'_>,
    blobs: &dyn BlobPort,
    device: &str,
    at: Timestamp,
    hashes: &[BlobId],
) -> StoreResult<ApplyReport> {
    require_device(tx, device)?;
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
        record_reported_absent(tx, device, hash, at)?;
        if deleted {
            report.deleted.push(hash.clone());
        } else {
            report.recorded_only.push(hash.clone());
        }
    }
    Ok(report)
}

impl ApplyReport {
    fn append(&mut self, mut other: Self) {
        self.deleted.append(&mut other.deleted);
        self.recorded_only.append(&mut other.recorded_only);
        self.kept.append(&mut other.kept);
        self.failed.append(&mut other.failed);
    }
}

/// Deletes the file if this device has it; returns whether it did.
fn remove_file(blobs: &dyn BlobPort, hash: &BlobId) -> Result<bool, PortError> {
    if !blobs.exists(hash)? {
        return Ok(false);
    }
    blobs.delete(hash)?;
    Ok(true)
}
