//! The archive location report: refreshed from this device's locations at start and on every file
//! add or remove, and fresh only while `checked_at` is younger than the configured age (T035,
//! T052, FR-011, FR-093).

mod common;

use brain_core::ids::BlobId;
use brain_core::ports::ClockPort;
use brain_core::ports_fakes::FixedClock;
use brain_core::settings::Settings;
use brain_store::archive_report::{self, ArchiveLocation, Holder};
use brain_store::db::{Query, Transactions};
use brain_store::source_repo;
use brain_store::time;
use common::fixtures::*;
use common::{read_both, test_db, TestDb, DEVICE, OTHER_DEVICE, UNKNOWN_DEVICE};

const DAY: i64 = 86_400;

fn blob(test: &TestDb, bytes: &[u8]) -> BlobId {
    let n = bytes.iter().map(|byte| u128::from(*byte)).sum::<u128>();
    let source = add_kept_source(test, n, &format!("file:{}", String::from_utf8_lossy(bytes)));
    let version = add_version(test, source, bytes);
    add_full_copy(test, version, bytes)
}

fn clock(seconds: i64) -> FixedClock {
    FixedClock::new(at(seconds))
}

fn report_row(test: &TestDb, device: &str, hash: &BlobId) -> Option<(bool, String)> {
    test.read(|db| {
        db.query_row(
            "SELECT present, checked_at FROM archive_location_report \
             WHERE sha256 = ?1 AND vault_device_uuid = ?2",
            &[&hash.as_str(), &device],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
    .unwrap()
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
    let test = test_db();
    let (held, gone, other) = (
        blob(&test, b"held"),
        blob(&test, b"gone"),
        blob(&test, b"other"),
    );
    test.write(|tx| source_repo::record_blob_location(tx, DEVICE, &held, "he/ld"))
        .unwrap();
    test.write(|tx| source_repo::record_blob_location(tx, DEVICE, &gone, "go/ne"))
        .unwrap();
    test.write(|tx| source_repo::mark_blob_absent(tx, DEVICE, &gone))
        .unwrap();
    test.write(|tx| source_repo::record_blob_location(tx, OTHER_DEVICE, &other, "ot/her"))
        .unwrap();

    let clock = clock(1_000_000);
    assert_eq!(
        test.write(|tx| archive_report::refresh(tx, DEVICE, &clock))
            .unwrap(),
        2
    );

    let checked = time::to_text(clock.now());
    assert_eq!(
        report_row(&test, DEVICE, &held),
        Some((true, checked.clone()))
    );
    assert_eq!(report_row(&test, DEVICE, &gone), Some((false, checked)));
    assert_eq!(
        report_row(&test, DEVICE, &other),
        None,
        "a device reports only for itself"
    );
    assert_eq!(report_row(&test, OTHER_DEVICE, &other), None);
}

#[test]
fn a_later_refresh_moves_checked_at_and_follows_the_locations() {
    let test = test_db();
    let hash = blob(&test, b"held");
    test.write(|tx| source_repo::record_blob_location(tx, DEVICE, &hash, "he/ld"))
        .unwrap();
    let clock = clock(1_000_000);
    test.write(|tx| archive_report::refresh(tx, DEVICE, &clock))
        .unwrap();

    clock.advance_seconds(5 * DAY);
    test.write(|tx| source_repo::mark_blob_absent(tx, DEVICE, &hash))
        .unwrap();
    test.write(|tx| archive_report::refresh(tx, DEVICE, &clock))
        .unwrap();
    assert_eq!(
        report_row(&test, DEVICE, &hash),
        Some((false, time::to_text(clock.now())))
    );
    assert_eq!(
        test.rows("archive_location_report"),
        1,
        "the row is refreshed in place"
    );
}

#[test]
fn only_a_registered_device_can_report() {
    let test = test_db();
    let result = test.write(|tx| archive_report::refresh(tx, UNKNOWN_DEVICE, &clock(1)));
    assert!(result.is_err());
    assert_eq!(test.rows("archive_location_report"), 0);
}

// ---- refreshed when a file is added or removed ----

#[test]
fn adding_a_file_records_its_location_and_reports_it() {
    let test = test_db();
    let hash = blob(&test, b"alpha");
    let clock = clock(2_000_000);
    test.write(|tx| archive_report::file_added(tx, DEVICE, &hash, "al/pha", &clock))
        .unwrap();

    let location = test
        .read(|db| source_repo::blob_location(db, DEVICE, &hash))
        .unwrap()
        .unwrap();
    assert_eq!((location.path.as_str(), location.present), ("al/pha", true));
    assert_eq!(
        report_row(&test, DEVICE, &hash),
        Some((true, time::to_text(clock.now())))
    );
}

#[test]
fn removing_a_file_marks_it_absent_and_reports_that() {
    let test = test_db();
    let hash = blob(&test, b"alpha");
    let clock = clock(2_000_000);
    test.write(|tx| archive_report::file_added(tx, DEVICE, &hash, "al/pha", &clock))
        .unwrap();
    clock.advance_seconds(DAY);
    test.write(|tx| archive_report::file_absent(tx, DEVICE, &hash, &clock))
        .unwrap();

    assert!(
        !test
            .read(|db| source_repo::blob_location(db, DEVICE, &hash))
            .unwrap()
            .unwrap()
            .present
    );
    assert_eq!(
        report_row(&test, DEVICE, &hash),
        Some((false, time::to_text(clock.now())))
    );
}

#[test]
fn removing_a_file_this_device_never_held_creates_no_report() {
    let test = test_db();
    let hash = blob(&test, b"alpha");
    test.write(|tx| archive_report::file_absent(tx, DEVICE, &hash, &clock(1)))
        .unwrap();
    assert_eq!(test.rows("archive_location_report"), 0);
    assert_eq!(test.rows("blob_location_no_sync"), 0);
}

// ---- freshness ----

fn report(test: &TestDb, device: &str, hash: &BlobId, present: bool, seconds: i64) {
    test.execute(
        "INSERT INTO archive_location_report (id, sha256, vault_device_uuid, present, checked_at)
         VALUES (?1 || ?2, ?1, ?2, ?3, ?4)
         ON CONFLICT (sha256, vault_device_uuid) DO UPDATE SET present = ?3, checked_at = ?4",
        rusqlite::params![hash.as_str(), device, present, time::to_text(at(seconds))],
    )
    .unwrap();
}

#[test]
fn a_fresh_positive_report_names_the_holder_with_its_date() {
    let test = test_db();
    let hash = blob(&test, b"alpha");
    report(&test, OTHER_DEVICE, &hash, true, 1_000_000);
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
    let test = test_db();
    let hash = blob(&test, b"alpha");
    report(&test, OTHER_DEVICE, &hash, true, 1_000_000);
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
    let test = test_db();
    let hash = blob(&test, b"alpha");
    report(&test, OTHER_DEVICE, &hash, true, 1_000_000);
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
    let test = test_db();
    let hash = blob(&test, b"alpha");
    // acquired_on_device is recorded provenance and is no proof of presence.
    assert_eq!(
        test.count(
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
    let test = test_db();
    let hash = blob(&test, b"alpha");
    report(&test, OTHER_DEVICE, &hash, false, 1_000_000);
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
    let test = test_db();
    let hash = blob(&test, b"alpha");
    report(&test, DEVICE, &hash, true, 1_000_000 + 20 * DAY);
    report(&test, OTHER_DEVICE, &hash, true, 1_000_000);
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
