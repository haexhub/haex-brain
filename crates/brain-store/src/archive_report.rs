//! The archive location report (FR-093): what this device last confirmed about the files it
//! holds, synchronised so that other devices can show the last confirmed holder.
//!
//! The report is refreshed when the host starts and whenever a file is added or removed. A
//! report is fresh while its `checked_at` is younger than `Settings.archive_report_max_age_days`;
//! only a fresh positive report identifies a current holder. Without one the location is
//! unknown, and `acquired_on_device` is never used as proof. Time comes from a `ClockPort`.

use brain_core::ids::{derive_archive_location_report_id, BlobId};
use brain_core::ports::{ClockPort, Timestamp};
use brain_core::settings::Settings;
use haex_crdt::CrdtTransaction;
use rusqlite::params;

use crate::codec::{require_device, timestamp};
use crate::db::Query;
use crate::error::StoreResult;
use crate::source_repo::{blob_id, blob_location, mark_blob_absent, record_blob_location};
use crate::time;

/// A device whose fresh report says it holds the file, with the date of that report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub device: String,
    pub checked_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveLocation {
    /// At least one fresh report says the file is held; every such device is listed.
    Known { holders: Vec<Holder> },
    /// No fresh positive report. `last_checked` is the date of the most recent report of any
    /// device, so it can still be shown.
    Unknown { last_checked: Option<Timestamp> },
}

/// Reports every location of `device` as it stands now and returns how many rows it wrote, in
/// the caller's transaction. Run at host start; rows of other devices are never touched.
pub fn refresh(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    clock: &dyn ClockPort,
) -> StoreResult<usize> {
    require_device(tx, device)?;
    let now = clock.now();
    let locations = tx.query_map(
        "SELECT sha256, present FROM blob_location_no_sync WHERE vault_device_uuid = ?1",
        &[&device],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
    )?;
    for (hash, present) in &locations {
        report(tx, device, &blob_id(hash)?, *present, now)?;
    }
    Ok(locations.len())
}

fn report(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    hash: &BlobId,
    present: bool,
    at: Timestamp,
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO archive_location_report (id, sha256, vault_device_uuid, present, checked_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (sha256, vault_device_uuid)
         DO UPDATE SET present = excluded.present, checked_at = excluded.checked_at",
        params![
            derive_archive_location_report_id(hash, device).to_string(),
            hash.as_str(),
            device,
            present,
            time::to_text(at)
        ],
    )?;
    Ok(())
}

/// A file was added on this device: records where it is and reports it.
pub fn file_added(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    hash: &BlobId,
    path: &str,
    clock: &dyn ClockPort,
) -> StoreResult<()> {
    record_blob_location(tx, device, hash, path)?;
    report(tx, device, hash, true, clock.now())
}

/// A file was removed from this device: marks it absent and reports that. A device that never
/// held the file has nothing to report, and a report it already made is only brought up to date.
pub fn file_absent(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    hash: &BlobId,
    clock: &dyn ClockPort,
) -> StoreResult<()> {
    let held = blob_location(tx, device, hash)?.is_some();
    mark_blob_absent(tx, device, hash)?;
    if held {
        report(tx, device, hash, false, clock.now())
    } else {
        mark_reported_absent(tx, device, hash, clock.now()).map(|_| ())
    }
}

/// Turns a positive report of `device` into a negative one. Returns whether there was one; a
/// negative or missing report stays as it is, so repeating the call changes nothing.
pub(crate) fn mark_reported_absent(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    hash: &BlobId,
    at: Timestamp,
) -> StoreResult<bool> {
    let changed = tx.execute(
        "UPDATE archive_location_report SET present = 0, checked_at = ?3
         WHERE sha256 = ?1 AND vault_device_uuid = ?2 AND present = 1",
        params![hash.as_str(), device, time::to_text(at)],
    )?;
    Ok(changed > 0)
}

/// Records this device's absence even when it never had a location row. Removal replay uses this
/// durable negative report to skip hashes already handled on this device.
pub(crate) fn record_reported_absent(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    hash: &BlobId,
    at: Timestamp,
) -> StoreResult<bool> {
    let changed = tx.execute(
        "INSERT INTO archive_location_report
             (id, sha256, vault_device_uuid, present, checked_at)
         VALUES (?1, ?2, ?3, 0, ?4)
         ON CONFLICT (sha256, vault_device_uuid)
         DO UPDATE SET present = 0, checked_at = excluded.checked_at
         WHERE archive_location_report.present = 1",
        params![
            derive_archive_location_report_id(hash, device).to_string(),
            hash.as_str(),
            device,
            time::to_text(at)
        ],
    )?;
    Ok(changed > 0)
}

/// Where the archived file for `hash` is, judged on the reports of all devices.
pub fn location_of(
    db: &mut impl Query,
    hash: &BlobId,
    settings: &Settings,
    clock: &dyn ClockPort,
) -> StoreResult<ArchiveLocation> {
    let rows = db.query_map(
        "SELECT vault_device_uuid, present, checked_at FROM archive_location_report
         WHERE sha256 = ?1 ORDER BY vault_device_uuid",
        &[&hash.as_str()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, String>(2)?,
            ))
        },
    )?;
    let now = clock.now();
    let max_age = i64::from(settings.archive_report_max_age_days);
    let mut holders = Vec::new();
    let mut last_checked: Option<Timestamp> = None;
    for (device, present, checked_at) in rows {
        let checked_at = timestamp("checked_at", &checked_at)?;
        last_checked = last_checked.max(Some(checked_at));
        if present && now.days_since(checked_at) < max_age {
            holders.push(Holder { device, checked_at });
        }
    }
    Ok(if holders.is_empty() {
        ArchiveLocation::Unknown { last_checked }
    } else {
        ArchiveLocation::Known { holders }
    })
}
