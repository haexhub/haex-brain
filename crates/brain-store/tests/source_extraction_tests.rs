//! Extractions and full copies in the source repository (T063g, FR-006, FR-096, FR-097): a
//! re-extraction is another extraction of the same version, recording one again changes nothing,
//! and a full copy holds the fingerprinted bytes, shares blob rows, keeps one text per
//! extraction, and each device records where it holds the files. Whether a full copy is kept at
//! all: `source_repo_tests`.

mod common;

use brain_core::actor::Actor;
use brain_core::ids::{
    BlobId, ExtractionFingerprint, SourceExtractionId, SourceId, SourceVersionId,
};
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Transactions;
use brain_store::history_removal::{remove_permanently, OwnerRemoval, RemovalTarget};
use brain_store::source_repo::{self, NewExtraction, NewFullCopy, NewSourceVersion, StoredBlob};
use brain_store::StoreError;
use common::fixtures::*;
use common::{read_both, test_db, TestDb, DEVICE, OTHER_DEVICE, UNKNOWN_DEVICE};

fn fingerprint(text: &str, extractor: &str) -> ExtractionFingerprint {
    ExtractionFingerprint::new(BlobId::of(text.as_bytes()), extractor, "quote-normalize/1").unwrap()
}

#[test]
fn a_re_extraction_is_another_extraction_of_the_same_version() {
    let (test, version) = seeded();
    let first = read_both!(test, |db| source_repo::extractions_of(db, version)).unwrap();
    assert_eq!(first.len(), 1, "the fixture recorded one");
    let newer = fingerprint("Neu extrahierter Text", "plain-text/2");
    let new = NewExtraction {
        source_version: version,
        path: None,
        fingerprint: &newer,
    };
    let id = test
        .write(|tx| source_repo::add_extraction(tx, &new))
        .unwrap();
    assert_eq!(id, SourceExtractionId::derive(&version, None, &newer));
    assert_eq!(
        test.write(|tx| source_repo::add_extraction(tx, &new))
            .unwrap(),
        id,
        "the same again"
    );

    let all = read_both!(test, |db| source_repo::extractions_of(db, version)).unwrap();
    assert_eq!(all.len(), 2);
    let stored = read_both!(test, |db| source_repo::extraction(db, id)).unwrap();
    assert_eq!(
        (stored.source_version, stored.path, stored.fingerprint),
        (version, None, newer)
    );
}

#[test]
fn an_extraction_needs_a_stored_version_that_was_not_removed() {
    let (test, version) = seeded();
    let print = fingerprint("Text", "plain-text/1");
    let unknown = brain_core::ids::SourceVersionId::from_uuid(uuid(404));
    let result = test.write(|tx| {
        source_repo::add_extraction(
            tx,
            &NewExtraction {
                source_version: unknown,
                path: None,
                fingerprint: &print,
            },
        )
    });
    assert!(
        matches!(
            result,
            Err(StoreError::NotFound {
                what: "source version",
                ..
            })
        ),
        "{result:?}"
    );

    let request = OwnerRemoval {
        actor: &Actor::User,
        reason: "x",
        at: at(9_000),
    };
    remove_permanently(
        &test,
        &MemoryBlobs::new(),
        DEVICE,
        &request,
        RemovalTarget::SourceVersion(version),
    )
    .unwrap();
    let result = test.write(|tx| {
        source_repo::add_extraction(
            tx,
            &NewExtraction {
                source_version: version,
                path: None,
                fingerprint: &print,
            },
        )
    });
    assert!(
        matches!(result, Err(StoreError::Removed { .. })),
        "{result:?}"
    );
    assert!(matches!(
        test.read(|db| source_repo::extraction(
            db,
            SourceExtractionId::derive(&version, None, &print)
        )),
        Err(StoreError::NotFound {
            what: "source extraction",
            ..
        })
    ));
}

#[test]
fn a_full_copy_keeps_one_text_per_extraction_and_adds_texts_of_later_ones() {
    let test = test_db();
    let source = add_kept_source(&test, 1, "file:paper.pdf");
    let pdf = b"%PDF-1.7";
    let version = add_version(&test, source, pdf);
    let (_, original) = blob_of(pdf);
    let old = add_extraction(&test, version, "alter Text");
    let new = add_extraction(&test, version, "neuer Text");
    let copy = |texts: &[(SourceExtractionId, source_repo::StoredBlob)]| {
        test.write(|tx| {
            source_repo::add_full_copy(
                tx,
                &NewFullCopy {
                    source_version: version,
                    original: &original,
                    texts,
                    requested_at: at(600_000),
                    made_on_device: DEVICE,
                },
            )
        })
    };
    copy(&[(old, blob_of(b"alter Text").1)]).unwrap();
    copy(&[
        (old, blob_of(b"alter Text").1),
        (new, blob_of(b"neuer Text").1),
    ])
    .unwrap();

    let stored = read_both!(test, |db| source_repo::full_copy(db, version))
        .unwrap()
        .unwrap();
    let mut expected = vec![
        (old, BlobId::of(b"alter Text")),
        (new, BlobId::of(b"neuer Text")),
    ];
    expected.sort_by_key(|(id, _)| id.to_string());
    assert_eq!(stored.texts, expected);
    assert_eq!((test.rows("full_copy"), test.rows("blob")), (1, 3));

    let foreign = add_version(
        &test,
        add_kept_source(&test, 2, "file:b.pdf"),
        b"%PDF-other",
    );
    let foreign_extraction =
        read_both!(test, |db| source_repo::extractions_of(db, foreign)).unwrap()[0].id;
    assert!(copy(&[(foreign_extraction, blob_of(b"x").1)]).is_err());
    assert_eq!(
        (test.rows("full_copy_extraction"), test.rows("blob")),
        (2, 3),
        "a failed copy writes nothing"
    );
}

fn version<'a>(source: SourceId, bytes: &[u8]) -> NewSourceVersion<'a> {
    NewSourceVersion {
        source_id: source,
        archive_hash: BlobId::of(bytes),
        byte_size: Some(bytes.len() as u64),
        content_type: None,
        retrieved_at: at(500_000),
        retrieved_from: "https://example.org/a",
        acquired_on_device: DEVICE,
        revision: None,
        page_count: None,
    }
}

fn full_copy(
    test: &TestDb,
    version: SourceVersionId,
    original: &StoredBlob,
) -> Result<(), StoreError> {
    test.write(|tx| {
        source_repo::add_full_copy(
            tx,
            &NewFullCopy {
                source_version: version,
                original,
                texts: &[],
                requested_at: at(600_000),
                made_on_device: DEVICE,
            },
        )
    })
}

// ---- full copies ----

#[test]
fn a_full_copy_holds_the_bytes_the_version_was_fingerprinted_from() {
    let test = test_db();
    let source = add_kept_source(&test, 1, "file:a.txt");
    let added = test
        .write(|tx| source_repo::add_source_version(tx, &version(source, b"alpha")))
        .unwrap();
    let (_, other) = blob_of(b"other bytes");
    assert!(full_copy(&test, added.id, &other).is_err());
    assert_eq!((test.rows("full_copy"), test.rows("blob")), (0, 0));
}

#[test]
fn identical_full_copies_of_two_sources_share_one_blob_row() {
    let test = test_db();
    let (_, blob) = blob_of(b"same bytes");
    for n in [1, 2] {
        let source = add_kept_source(&test, n, &format!("file:{n}.txt"));
        let added = test
            .write(|tx| source_repo::add_source_version(tx, &version(source, b"same bytes")))
            .unwrap();
        full_copy(&test, added.id, &blob).unwrap();
    }
    assert_eq!((test.rows("full_copy"), test.rows("blob")), (2, 1));
}

#[test]
fn a_blob_hash_with_two_sizes_is_refused() {
    let test = test_db();
    let (hash, right) = blob_of(b"alpha");
    let wrong = StoredBlob { hash, size: 999 };
    let mut versions = Vec::new();
    for n in [1, 2] {
        let source = add_kept_source(&test, n, &format!("file:{n}.txt"));
        versions.push(
            test.write(|tx| source_repo::add_source_version(tx, &version(source, b"alpha")))
                .unwrap()
                .id,
        );
    }
    full_copy(&test, versions[0], &right).unwrap();
    let result = full_copy(&test, versions[1], &wrong);
    assert!(
        matches!(
            result,
            Err(StoreError::Invalid {
                field: "blob size",
                ..
            })
        ),
        "{result:?}"
    );
    assert_eq!(test.rows("full_copy"), 1);
}

#[test]
fn turning_the_request_off_keeps_the_full_copies_already_made() {
    let test = test_db();
    let source = add_kept_source(&test, 1, "file:a.txt");
    let added = test
        .write(|tx| source_repo::add_source_version(tx, &version(source, b"alpha")))
        .unwrap();
    full_copy(&test, added.id, &blob_of(b"alpha").1).unwrap();
    test.write(|tx| source_repo::set_keep_full_copy(tx, source, false))
        .unwrap();
    assert!(test
        .read(|db| source_repo::full_copy(db, added.id))
        .unwrap()
        .is_some());
    assert!(matches!(
        test.write(|tx| source_repo::set_keep_full_copy(tx, source_id(404), true)),
        Err(StoreError::NotFound { what: "source", .. })
    ));
}

// ---- where files are held ----

#[test]
fn a_device_records_where_it_holds_a_file_and_when_it_no_longer_does() {
    let test = test_db();
    let source = add_kept_source(&test, 1, "file:a.txt");
    let version = add_version(&test, source, b"alpha");
    let hash = add_full_copy(&test, version, b"alpha");

    assert_eq!(
        read_both!(test, |db| source_repo::blob_location(db, DEVICE, &hash)).unwrap(),
        None
    );
    test.write(|tx| source_repo::record_blob_location(tx, DEVICE, &hash, "al/pha"))
        .unwrap();
    let location = read_both!(test, |db| source_repo::blob_location(db, DEVICE, &hash))
        .unwrap()
        .unwrap();
    assert_eq!((location.path.as_str(), location.present), ("al/pha", true));
    assert_eq!(
        read_both!(test, |db| source_repo::blob_location(
            db,
            OTHER_DEVICE,
            &hash
        ))
        .unwrap(),
        None
    );

    test.write(|tx| source_repo::mark_blob_absent(tx, DEVICE, &hash))
        .unwrap();
    assert!(
        !read_both!(test, |db| source_repo::blob_location(db, DEVICE, &hash))
            .unwrap()
            .unwrap()
            .present
    );
    test.write(|tx| source_repo::record_blob_location(tx, DEVICE, &hash, "al/pha"))
        .unwrap();
    assert!(
        read_both!(test, |db| source_repo::blob_location(db, DEVICE, &hash))
            .unwrap()
            .unwrap()
            .present
    );
}

#[test]
fn a_location_needs_a_registered_device_and_a_known_blob() {
    let test = test_db();
    let source = add_kept_source(&test, 1, "file:a.txt");
    let version = add_version(&test, source, b"alpha");
    let hash = add_full_copy(&test, version, b"alpha");
    assert!(test
        .write(|tx| source_repo::record_blob_location(tx, UNKNOWN_DEVICE, &hash, "al/pha"))
        .is_err());
    assert!(test
        .write(|tx| source_repo::record_blob_location(
            tx,
            DEVICE,
            &BlobId::of(b"never stored"),
            "x/y"
        ))
        .is_err());
    assert!(test
        .write(|tx| source_repo::record_blob_location(tx, DEVICE, &hash, "/absolute"))
        .is_err());
    assert_eq!(test.rows("blob_location_no_sync"), 0);
}
