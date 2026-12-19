//! The archive location report: refreshed from this device's locations at start and on every file
//! add or remove, and fresh only while `checked_at` is younger than the configured age (T035,
//! T052, FR-011, FR-093).

mod common;

use brain_core::ids::BlobId;
use brain_core::ports::ClockPort;
use brain_core::ports_fakes::FixedClock;
use brain_core::settings::Settings;
use brain_store::archive_report::{self, ArchiveLocation, Holder};
use brain_store::db::Raw;
use brain_store::source_repo;
use brain_store::time;
use common::fixtures::*;
use common::{count, crdt_db, db, read_both, rows, DEVICE, OTHER_DEVICE, UNKNOWN_DEVICE};
use rusqlite::Connection;

const DAY: i64 = 86_400;

fn blob(conn: &Connection, bytes: &[u8]) -> BlobId {
    let n = bytes.iter().map(|byte| u128::from(*byte)).sum::<u128>();
    let source = add_kept_source(conn, n, &format!("file:{}", String::from_utf8_lossy(bytes)));
    let version = add_version(conn, source, bytes);
    add_full_copy(conn, version, bytes)
}

fn clock(seconds: i64) -> FixedClock {
    FixedClock::new(at(seconds))
}

fn report_row(conn: &Connection, device: &str, hash: &BlobId) -> Option<(bool, String)> {
    conn.query_row(
        "SELECT present, checked_at FROM archive_location_report WHERE sha256 = ?1 AND vault_device_uuid = ?2",
        [hash.as_str(), device],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .ok()
}

fn settings(days: u32) -> Settings {
    Settings {
        archive_report_max_age_days: days,
        ..Settings::default()
    }
}

// ---- refreshed at start ----

#[test]
fn the_refresh_at_start_reports_every_location_of_this_device() {
    let conn = db();
    let (held, gone, other) = (
        blob(&conn, b"held"),
        blob(&conn, b"gone"),
        blob(&conn, b"other"),
    );
    source_repo::record_blob_location(&conn, DEVICE, &held, "he/ld").unwrap();
    source_repo::record_blob_location(&conn, DEVICE, &gone, "go/ne").unwrap();
    source_repo::mark_blob_absent(&conn, DEVICE, &gone).unwrap();
    source_repo::record_blob_location(&conn, OTHER_DEVICE, &other, "ot/her").unwrap();

    let clock = clock(1_000_000);
    assert_eq!(archive_report::refresh(&conn, DEVICE, &clock).unwrap(), 2);

    let checked = time::to_text(clock.now());
    assert_eq!(
        report_row(&conn, DEVICE, &held),
        Some((true, checked.clone()))
    );
    assert_eq!(report_row(&conn, DEVICE, &gone), Some((false, checked)));
    assert_eq!(
        report_row(&conn, DEVICE, &other),
        None,
        "a device reports only for itself"
    );
    assert_eq!(report_row(&conn, OTHER_DEVICE, &other), None);
}

#[test]
fn a_later_refresh_moves_checked_at_and_follows_the_locations() {
    let conn = db();
    let hash = blob(&conn, b"held");
    source_repo::record_blob_location(&conn, DEVICE, &hash, "he/ld").unwrap();
    let clock = clock(1_000_000);
    archive_report::refresh(&conn, DEVICE, &clock).unwrap();

    clock.advance_seconds(5 * DAY);
    source_repo::mark_blob_absent(&conn, DEVICE, &hash).unwrap();
    archive_report::refresh(&conn, DEVICE, &clock).unwrap();
    assert_eq!(
        report_row(&conn, DEVICE, &hash),
        Some((false, time::to_text(clock.now())))
    );
    assert_eq!(
        rows(&conn, "archive_location_report"),
        1,
        "the row is refreshed in place"
    );
}

#[test]
fn only_a_registered_device_can_report() {
    let conn = db();
    let result = archive_report::refresh(&conn, UNKNOWN_DEVICE, &clock(1));
    assert!(result.is_err());
    assert_eq!(rows(&conn, "archive_location_report"), 0);
}

// ---- refreshed when a file is added or removed ----

#[test]
fn adding_a_file_records_its_location_and_reports_it() {
    let conn = db();
    let hash = blob(&conn, b"alpha");
    let clock = clock(2_000_000);
    archive_report::file_added(&conn, DEVICE, &hash, "al/pha", &clock).unwrap();

    let location = source_repo::blob_location(&mut Raw(&conn), DEVICE, &hash)
        .unwrap()
        .unwrap();
    assert_eq!((location.path.as_str(), location.present), ("al/pha", true));
    assert_eq!(
        report_row(&conn, DEVICE, &hash),
        Some((true, time::to_text(clock.now())))
    );
}

#[test]
fn removing_a_file_marks_it_absent_and_reports_that() {
    let conn = db();
    let hash = blob(&conn, b"alpha");
    let clock = clock(2_000_000);
    archive_report::file_added(&conn, DEVICE, &hash, "al/pha", &clock).unwrap();
    clock.advance_seconds(DAY);
    archive_report::file_absent(&conn, DEVICE, &hash, &clock).unwrap();

    assert!(
        !source_repo::blob_location(&mut Raw(&conn), DEVICE, &hash)
            .unwrap()
            .unwrap()
            .present
    );
    assert_eq!(
        report_row(&conn, DEVICE, &hash),
        Some((false, time::to_text(clock.now())))
    );
}

#[test]
fn removing_a_file_this_device_never_held_creates_no_report() {
    let conn = db();
    let hash = blob(&conn, b"alpha");
    archive_report::file_absent(&conn, DEVICE, &hash, &clock(1)).unwrap();
    assert_eq!(rows(&conn, "archive_location_report"), 0);
    assert_eq!(rows(&conn, "blob_location_no_sync"), 0);
}

// ---- freshness ----

fn report(conn: &Connection, device: &str, hash: &BlobId, present: bool, seconds: i64) {
    conn.execute(
        "INSERT INTO archive_location_report (id, sha256, vault_device_uuid, present, checked_at)
         VALUES (?1 || ?2, ?1, ?2, ?3, ?4)
         ON CONFLICT (sha256, vault_device_uuid) DO UPDATE SET present = ?3, checked_at = ?4",
        rusqlite::params![hash.as_str(), device, present, time::to_text(at(seconds))],
    )
    .unwrap();
}

#[test]
fn a_fresh_positive_report_names_the_holder_with_its_date() {
    let (test, conn) = crdt_db("a-fresh-positive-report");
    let hash = blob(&conn, b"alpha");
    report(&conn, OTHER_DEVICE, &hash, true, 1_000_000);
    let now = clock(1_000_000 + 10 * DAY);
    assert_eq!(
        read_both!(test, |db| archive_report::location_of(
            db,
            &hash,
            &Settings::default(),
            &now
        ))
        .unwrap(),
        ArchiveLocation::Known {
            holders: vec![Holder {
                device: OTHER_DEVICE.into(),
                checked_at: at(1_000_000)
            }]
        }
    );
}

#[test]
fn a_report_is_fresh_only_while_it_is_younger_than_the_configured_age() {
    let (test, conn) = crdt_db("a-report-is-fresh");
    let hash = blob(&conn, b"alpha");
    report(&conn, OTHER_DEVICE, &hash, true, 1_000_000);
    let known = |now: i64, days: u32| {
        matches!(
            read_both!(test, |db| archive_report::location_of(
                db,
                &hash,
                &settings(days),
                &clock(now)
            ))
            .unwrap(),
            ArchiveLocation::Known { .. }
        )
    };
    assert!(
        known(1_000_000 + 30 * DAY - 1, 30),
        "one second younger than 30 days"
    );
    assert!(
        !known(1_000_000 + 30 * DAY, 30),
        "exactly 30 days is no longer younger"
    );
    assert!(!known(1_000_000 + 45 * DAY, 30));
    assert!(known(1_000_000 + 45 * DAY, 60), "the age is a setting");
    assert!(!known(1_000_000 + 8 * DAY, 7));
}

#[test]
fn a_stale_report_says_unknown_but_still_shows_when_it_was_last_checked() {
    let (test, conn) = crdt_db("a-stale-report-says");
    let hash = blob(&conn, b"alpha");
    report(&conn, OTHER_DEVICE, &hash, true, 1_000_000);
    let location = read_both!(test, |db| archive_report::location_of(
        db,
        &hash,
        &Settings::default(),
        &clock(1_000_000 + 90 * DAY),
    ))
    .unwrap();
    assert_eq!(
        location,
        ArchiveLocation::Unknown {
            last_checked: Some(at(1_000_000))
        }
    );
}

#[test]
fn without_any_report_the_location_is_unknown() {
    let (test, conn) = crdt_db("without-any-report-the");
    let hash = blob(&conn, b"alpha");
    // acquired_on_device is recorded provenance and is no proof of presence.
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM source_version WHERE acquired_on_device = ?1",
            &[&DEVICE]
        ),
        1
    );
    assert_eq!(
        read_both!(test, |db| archive_report::location_of(
            db,
            &hash,
            &Settings::default(),
            &clock(1)
        ))
        .unwrap(),
        ArchiveLocation::Unknown { last_checked: None }
    );
}

#[test]
fn a_fresh_negative_report_is_no_holder() {
    let (test, conn) = crdt_db("a-fresh-negative-report");
    let hash = blob(&conn, b"alpha");
    report(&conn, OTHER_DEVICE, &hash, false, 1_000_000);
    assert_eq!(
        read_both!(test, |db| archive_report::location_of(
            db,
            &hash,
            &Settings::default(),
            &clock(1_000_100)
        ))
        .unwrap(),
        ArchiveLocation::Unknown {
            last_checked: Some(at(1_000_000))
        }
    );
}

#[test]
fn only_the_fresh_positive_reports_of_several_devices_count() {
    let (test, conn) = crdt_db("only-the-fresh-positive");
    let hash = blob(&conn, b"alpha");
    report(&conn, DEVICE, &hash, true, 1_000_000 + 20 * DAY);
    report(&conn, OTHER_DEVICE, &hash, true, 1_000_000);
    let location = read_both!(test, |db| archive_report::location_of(
        db,
        &hash,
        &Settings::default(),
        &clock(1_000_000 + 40 * DAY),
    ))
    .unwrap();
    assert_eq!(
        location,
        ArchiveLocation::Known {
            holders: vec![Holder {
                device: DEVICE.into(),
                checked_at: at(1_000_000 + 20 * DAY)
            }]
        },
        "the stale report of the other device does not identify a holder"
    );
}
