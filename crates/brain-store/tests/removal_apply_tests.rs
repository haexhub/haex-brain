//! Per-device removal (T034, T051, FR-061): a device that receives a `removed_content` row uses
//! `removed_content_blob` to delete each local file, clears its location row and updates its
//! report; a device without the file only records the removal. Applying is idempotent. Only a
//! full copy keeps a file (T063g); a fingerprint alone never does.

mod common;

use brain_core::actor::Actor;
use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_core::ports::{BlobPort, PortResult};
use brain_core::ports_fakes::{FixedClock, MemoryBlobs};
use brain_store::db::{Query, Transactions};
use brain_store::history_removal::{
    apply_pending_removals, remove_permanently, ApplyReport, OwnerRemoval, RemovalTarget,
};
use brain_store::source_repo;
use brain_store::time;
use common::fixtures::*;
use common::{test_db, TestDb, DEVICE, OTHER_DEVICE};

fn clock() -> FixedClock {
    FixedClock::new(at(4_000_000))
}

/// What a device holds after it received `removed_content` rows through synchronisation: the
/// version rows are gone, the removal rows and hashes are there.
fn receive_removal(test: &TestDb, id: &str, hashes: &[&BlobId]) {
    test.execute("INSERT INTO removed_content (id, kind, removed_at, reason) VALUES (?1, 'source_version', '2026-03-01T00:00:00Z', 'license')", &[&id])
    .unwrap();
    for hash in hashes {
        test.execute(
            "INSERT INTO removed_content_blob (id, removed_content_id, sha256)
             VALUES (?1 || ?2, ?1, ?2)",
            &[&id, &hash.as_str()],
        )
        .unwrap();
    }
}

/// A blob row, optionally a file on this device with its location and a positive report.
fn holding(test: &TestDb, blobs: &MemoryBlobs, bytes: &[u8], device: &str) -> BlobId {
    let (hash, blob) = blob_of(bytes);
    test.execute(
        "INSERT INTO blob (sha256, size) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        rusqlite::params![hash.as_str(), blob.size as i64],
    )
    .unwrap();
    blobs.put(bytes).unwrap();
    test.write(|tx| source_repo::record_blob_location(tx, device, &hash, "ab/cd"))
        .unwrap();
    test.execute("INSERT INTO archive_location_report (id, sha256, vault_device_uuid, present, checked_at) VALUES (?1 || ?2, ?1, ?2, 1, '2026-01-01T00:00:00Z')", &[&hash.as_str(), &device])
    .unwrap();
    hash
}

fn report(test: &TestDb, device: &str, hash: &BlobId) -> Option<(bool, String)> {
    test.read(|db| {
        db.query_row(
            "SELECT present, checked_at FROM archive_location_report WHERE sha256 = ?1 AND vault_device_uuid = ?2",
            &[&hash.as_str(), &device],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    })
    .unwrap()
}

#[test]
fn a_device_with_the_file_deletes_it_clears_its_location_and_updates_its_report() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let hash = holding(&test, &blobs, b"secret bytes", DEVICE);
    receive_removal(&test, "v1", &[&hash]);

    let applied = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert_eq!(applied.deleted, vec![hash.clone()]);
    assert!(applied.failed.is_empty());
    assert!(!blobs.exists(&hash).unwrap());
    assert_eq!(test.rows("blob_location_no_sync"), 0);
    assert_eq!(
        report(&test, DEVICE, &hash),
        Some((false, time::to_text(at(4_000_000))))
    );
    assert_eq!(test.rows("removed_content"), 1, "the removal record stays");
}

#[test]
fn a_device_without_the_file_only_records_the_removal() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let (hash, blob) = blob_of(b"never held here");
    test.execute(
        "INSERT INTO blob (sha256, size) VALUES (?1, ?2)",
        rusqlite::params![hash.as_str(), blob.size as i64],
    )
    .unwrap();
    receive_removal(&test, "v1", &[&hash]);

    let applied = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert!(applied.deleted.is_empty());
    assert_eq!(applied.recorded_only, vec![hash.clone()]);
    assert!(applied.failed.is_empty());
    assert_eq!(
        test.rows("archive_location_report"),
        1,
        "the absent report prevents this hash from being retried forever"
    );
    assert_eq!(test.rows("removed_content_blob"), 1);
}

#[test]
fn a_hash_never_held_here_is_recorded_once_and_skipped_by_the_next_run() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let (hash, blob) = blob_of(b"never held here");
    test.execute(
        "INSERT INTO blob (sha256, size) VALUES (?1, ?2)",
        rusqlite::params![hash.as_str(), blob.size as i64],
    )
    .unwrap();
    receive_removal(&test, "v1", &[&hash]);
    let first = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert_eq!(first.recorded_only, vec![hash.clone()]);
    let after_first = report(&test, DEVICE, &hash);

    // Without the skip, the hash would be reported as recorded only again.
    let later = FixedClock::new(at(9_000_000));
    let again = apply_pending_removals(&test, &blobs, DEVICE, &later).unwrap();
    assert_eq!(
        again,
        ApplyReport::default(),
        "the absent report skips the hash"
    );
    assert_eq!(report(&test, DEVICE, &hash), after_first);
}

#[test]
fn more_pending_hashes_than_one_batch_are_all_deleted_and_reported() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let mut hashes: Vec<BlobId> = (0..130)
        .map(|n| holding(&test, &blobs, format!("file {n}").as_bytes(), DEVICE))
        .collect();
    receive_removal(&test, "v1", &hashes.iter().collect::<Vec<_>>());

    let applied = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    hashes.sort();
    assert_eq!(applied.deleted, hashes);
    assert!(hashes.iter().all(|hash| !blobs.exists(hash).unwrap()));
    assert_eq!(test.rows("blob_location_no_sync"), 0);
    assert_eq!(
        test.count(
            "SELECT count(*) FROM archive_location_report WHERE present = 0",
            &[]
        ),
        130
    );
}

#[test]
fn a_location_whose_file_is_gone_is_cleared_and_reported_absent() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let hash = holding(&test, &blobs, b"lost bytes", DEVICE);
    blobs.delete(&hash).unwrap();
    receive_removal(&test, "v1", &[&hash]);

    let applied = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert_eq!(applied.recorded_only, vec![hash.clone()]);
    assert_eq!(test.rows("blob_location_no_sync"), 0);
    assert!(!report(&test, DEVICE, &hash).unwrap().0);
}

#[test]
fn applying_twice_changes_nothing_the_second_time() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let hash = holding(&test, &blobs, b"secret bytes", DEVICE);
    receive_removal(&test, "v1", &[&hash]);
    apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    let after_first = report(&test, DEVICE, &hash);

    let later = FixedClock::new(at(9_000_000));
    let again = apply_pending_removals(&test, &blobs, DEVICE, &later).unwrap();
    assert!(again.deleted.is_empty() && again.failed.is_empty());
    assert_eq!(
        report(&test, DEVICE, &hash),
        after_first,
        "the report is not touched again"
    );
    assert_eq!(
        (
            test.rows("removed_content"),
            test.rows("removed_content_blob")
        ),
        (1, 1)
    );
}

#[test]
fn a_removal_that_arrives_later_is_applied_by_the_next_run() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let first = holding(&test, &blobs, b"first", DEVICE);
    let second = holding(&test, &blobs, b"second", DEVICE);
    receive_removal(&test, "v1", &[&first]);
    apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert!(blobs.exists(&second).unwrap());

    receive_removal(&test, "v2", &[&second]);
    let applied = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert_eq!(applied.deleted, vec![second.clone()]);
    assert!(!blobs.exists(&second).unwrap());
}

#[test]
fn a_hash_named_by_two_removals_is_handled_once() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let hash = holding(&test, &blobs, b"shared", DEVICE);
    receive_removal(&test, "v1", &[&hash]);
    receive_removal(&test, "v2", &[&hash]);
    let applied = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert_eq!(applied.deleted, vec![hash]);
}

#[test]
fn a_file_that_a_live_full_copy_still_holds_is_kept() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let hash = holding(&test, &blobs, SOURCE_TEXT.as_bytes(), DEVICE);
    let source = add_kept_source(&test, 1, "file:copy.txt");
    let version = add_version(&test, source, SOURCE_TEXT.as_bytes());
    add_full_copy(&test, version, SOURCE_TEXT.as_bytes());
    receive_removal(&test, "elsewhere", &[&hash]);

    let applied = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert_eq!(applied.kept, vec![hash.clone()]);
    assert!(blobs.exists(&hash).unwrap());
    assert_eq!(test.rows("blob_location_no_sync"), 1);
    assert!(report(&test, DEVICE, &hash).unwrap().0);
}

#[test]
fn a_live_version_without_a_full_copy_does_not_keep_a_removed_file() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let hash = holding(&test, &blobs, SOURCE_TEXT.as_bytes(), DEVICE);
    // Fingerprinted from the same bytes, but nobody asked to keep them.
    let source = add_source(&test, 1, "file:copy.txt");
    add_version(&test, source, SOURCE_TEXT.as_bytes());
    receive_removal(&test, "elsewhere", &[&hash]);

    let applied = apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();
    assert_eq!(applied.deleted, vec![hash.clone()]);
    assert!(!blobs.exists(&hash).unwrap());
}

#[test]
fn removing_a_full_copy_deletes_its_files_on_every_device_that_holds_them() {
    let test = test_db();
    let source = add_kept_source(&test, 1, "file:paper.pdf");
    let pdf = b"%PDF-1.7 original bytes";
    let version = add_version(&test, source, pdf);
    let extraction = add_extraction(&test, version, "Extrahierter Text");
    let (_, original) = blob_of(pdf);
    let (text_hash, text) = blob_of("Extrahierter Text".as_bytes());
    test.write(|tx| {
        source_repo::add_full_copy(
            tx,
            &source_repo::NewFullCopy {
                source_version: version,
                original: &original,
                texts: &[(extraction, text)],
                requested_at: at(600_000),
                made_on_device: DEVICE,
            },
        )
    })
    .unwrap();
    // Both devices hold both files.
    let (here, there) = (MemoryBlobs::new(), MemoryBlobs::new());
    for (blobs, device) in [(&here, DEVICE), (&there, OTHER_DEVICE)] {
        for bytes in [&pdf[..], "Extrahierter Text".as_bytes()] {
            let hash = blobs.put(bytes).unwrap();
            test.write(|tx| source_repo::record_blob_location(tx, device, &hash, "ab/cd"))
                .unwrap();
        }
    }
    let mut files = vec![original.hash.clone(), text_hash];
    files.sort();

    let outcome = remove_permanently(
        &test,
        &here,
        DEVICE,
        &OwnerRemoval {
            actor: &Actor::User,
            reason: "license withdrawn",
            at: at(3_000_000),
        },
        RemovalTarget::SourceVersion(version),
    )
    .unwrap();
    assert_eq!(outcome.files.deleted, files);
    assert_eq!(test.rows("removed_content_blob"), 2);
    assert_eq!(
        (test.rows("full_copy"), test.rows("full_copy_extraction")),
        (0, 0)
    );

    // The other device receives the rows and applies the removal to its own files.
    let applied = apply_pending_removals(&test, &there, OTHER_DEVICE, &clock()).unwrap();
    assert_eq!(applied.deleted, files);
    for hash in &files {
        assert!(!here.exists(hash).unwrap() && !there.exists(hash).unwrap());
    }
    assert_eq!(test.rows("blob_location_no_sync"), 0);
}

#[test]
fn only_this_devices_rows_are_touched() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let hash = holding(&test, &blobs, b"secret bytes", DEVICE);
    test.write(|tx| source_repo::record_blob_location(tx, OTHER_DEVICE, &hash, "ab/cd"))
        .unwrap();
    test.execute("INSERT INTO archive_location_report (id, sha256, vault_device_uuid, present, checked_at) VALUES (?1 || ?2, ?1, ?2, 1, '2026-01-01T00:00:00Z')", &[&hash.as_str(), &OTHER_DEVICE])
    .unwrap();
    receive_removal(&test, "v1", &[&hash]);
    apply_pending_removals(&test, &blobs, DEVICE, &clock()).unwrap();

    assert!(test
        .read(|db| source_repo::blob_location(db, OTHER_DEVICE, &hash))
        .unwrap()
        .is_some());
    assert!(report(&test, OTHER_DEVICE, &hash).unwrap().0);
}

#[test]
fn a_device_that_is_not_registered_cannot_apply() {
    let test = test_db();
    let result =
        apply_pending_removals(&test, &MemoryBlobs::new(), common::UNKNOWN_DEVICE, &clock());
    assert!(result.is_err());
}

/// A blob store whose deletes fail with the given error, to see what a failed file does.
struct BrokenDelete(MemoryBlobs);

impl BlobPort for BrokenDelete {
    fn put(&self, bytes: &[u8]) -> PortResult<BlobId> {
        self.0.put(bytes)
    }
    fn get(&self, id: &BlobId) -> PortResult<Vec<u8>> {
        self.0.get(id)
    }
    fn exists(&self, id: &BlobId) -> PortResult<bool> {
        self.0.exists(id)
    }
    fn delete(&self, _: &BlobId) -> PortResult<()> {
        Err(PortError::Failed {
            port: "BlobPort",
            detail: "disk is read-only".into(),
        })
    }
}

#[test]
fn a_file_that_cannot_be_deleted_is_reported_and_retried_without_blocking_the_others() {
    let test = test_db();
    let memory = MemoryBlobs::new();
    let stuck = holding(&test, &memory, b"stuck", DEVICE);
    receive_removal(&test, "v1", &[&stuck]);
    let broken = BrokenDelete(memory);

    let applied = apply_pending_removals(&test, &broken, DEVICE, &clock()).unwrap();
    assert_eq!(applied.failed.len(), 1);
    assert_eq!(applied.failed[0].0, stuck);
    assert!(applied.deleted.is_empty());
    assert_eq!(
        test.rows("blob_location_no_sync"),
        1,
        "the location stays so that the next run retries"
    );
    assert!(report(&test, DEVICE, &stuck).unwrap().0);

    let fixed = broken.0;
    let retried = apply_pending_removals(&test, &fixed, DEVICE, &clock()).unwrap();
    assert_eq!(retried.deleted, vec![stuck]);
}
