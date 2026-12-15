//! The source repository: sources with their license and full-copy request, version
//! fingerprints derived from source and archive hash, extractions, full copies with shared blob
//! rows, rating history and blob locations (T030, T048, T063g, FR-006, FR-007, FR-008, FR-096).

mod common;

use brain_core::credibility::{Level, RatedBy, Rating};
use brain_core::ids::{BlobId, SourceId, SourceVersionId};
use brain_core::package::license::{KnownLicense, LicenseStatus};
use brain_store::source_repo::{
    self, NewFullCopy, NewSource, NewSourceVersion, SourceKind, SourceType, StoredBlob,
};
use brain_store::StoreError;
use common::fixtures::*;
use common::{count, db, rows, DEVICE, OTHER_DEVICE, UNKNOWN_DEVICE};
use rusqlite::Connection;

fn version<'a>(source: SourceId, bytes: &[u8]) -> NewSourceVersion<'a> {
    NewSourceVersion {
        source_id: source,
        archive_hash: BlobId::of(bytes),
        byte_size: Some(bytes.len() as u64),
        content_type: Some("text/html; charset=utf-8"),
        retrieved_at: at(500_000),
        retrieved_from: "https://example.org/a",
        acquired_on_device: DEVICE,
        revision: None,
        page_count: None,
    }
}

fn full_copy(
    conn: &Connection,
    version: SourceVersionId,
    original: &StoredBlob,
) -> Result<(), StoreError> {
    source_repo::add_full_copy(
        conn,
        &NewFullCopy {
            source_version: version,
            original,
            texts: &[],
            requested_at: at(600_000),
            made_on_device: DEVICE,
        },
    )
}

// ---- sources and licenses ----

#[test]
fn a_known_license_round_trips_with_every_term() {
    let conn = db();
    let license = LicenseStatus::Known(KnownLicense {
        name: "CC-BY-SA-4.0".into(),
        allows_redistribution: true,
        allows_quotation: true,
        requires_attribution: true,
        requires_share_alike: true,
    });
    source_repo::add_source(
        &conn,
        &NewSource {
            id: source_id(1),
            locator: "HTTPS://Example.ORG:443/doc/#top",
            kind: SourceKind::Secondary,
            ty: SourceType::Web,
            publisher_id: Some("pub-1"),
            license: &license,
            license_text_ref: Some("LICENSE"),
            keep_full_copy: true,
        },
    )
    .unwrap();
    let stored = source_repo::source(&conn, source_id(1)).unwrap();
    assert_eq!(stored.license, license);
    assert_eq!(
        stored.locator, "https://example.org/doc",
        "the locator is stored normalised"
    );
    assert_eq!(
        (stored.kind, stored.ty),
        (SourceKind::Secondary, SourceType::Web)
    );
    assert_eq!(stored.publisher_id.as_deref(), Some("pub-1"));
    assert_eq!(stored.license_text_ref.as_deref(), Some("LICENSE"));
    assert!(stored.keep_full_copy);
    assert_eq!(
        source_repo::find_source_by_locator(&conn, "https://example.org/doc/").unwrap(),
        Some(source_id(1))
    );
    assert_eq!(
        source_repo::find_source_by_locator(&conn, "https://other.org").unwrap(),
        None
    );
}

#[test]
fn an_unknown_license_stays_unknown() {
    let conn = db();
    let id = add_source(&conn, 1, "file:notes.txt");
    let stored = source_repo::source(&conn, id).unwrap();
    assert_eq!(stored.license, LicenseStatus::Unknown);
    assert_eq!(stored.license.statement(), "unknown");
}

#[test]
fn the_license_can_be_established_later_but_not_the_identity() {
    let conn = db();
    let id = add_source(&conn, 1, "file:notes.txt");
    let known = LicenseStatus::Known(KnownLicense {
        name: "MIT".into(),
        allows_redistribution: true,
        allows_quotation: true,
        requires_attribution: true,
        requires_share_alike: false,
    });
    source_repo::set_license(&conn, id, &known, Some("LICENSE.txt")).unwrap();
    let stored = source_repo::source(&conn, id).unwrap();
    assert_eq!(stored.license, known);
    assert_eq!(stored.license_text_ref.as_deref(), Some("LICENSE.txt"));
}

#[test]
fn an_unknown_source_is_not_found() {
    let conn = db();
    let result = source_repo::source(&conn, source_id(404));
    assert!(
        matches!(result, Err(StoreError::NotFound { what: "source", .. })),
        "{result:?}"
    );
}

// ---- versions ----

#[test]
fn a_version_id_is_derived_from_the_source_and_the_archive_hash_and_its_fingerprint_round_trips() {
    let conn = db();
    let source = add_source(&conn, 1, "file:notes.txt");
    let mut new = version(source, b"alpha");
    new.page_count = Some(3);
    let added = source_repo::add_source_version(&conn, &new).unwrap();
    assert!(added.created);
    assert_eq!(
        added.id,
        SourceVersionId::derive(&source, &BlobId::of(b"alpha"))
    );

    let stored = source_repo::source_version(&conn, added.id).unwrap();
    assert_eq!(stored.source_id, source);
    assert_eq!(stored.archive_hash, BlobId::of(b"alpha"));
    assert_eq!(stored.byte_size, Some(5));
    assert_eq!(
        stored.content_type.as_deref(),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(stored.page_count, Some(3));
    assert_eq!(stored.retrieved_at, at(500_000));
    assert_eq!(stored.retrieved_from, "https://example.org/a");
    assert_eq!(stored.acquired_on_device, DEVICE);
    assert_eq!(stored.revision, None);
}

#[test]
fn a_version_without_a_content_type_reads_back_without_one() {
    let conn = db();
    let source = add_source(&conn, 1, "file:notes.txt");
    let mut new = version(source, b"alpha");
    new.content_type = None;
    let added = source_repo::add_source_version(&conn, &new).unwrap();
    assert_eq!(
        source_repo::source_version(&conn, added.id)
            .unwrap()
            .content_type,
        None
    );
}

#[test]
fn a_version_stores_no_content_and_no_blob() {
    let conn = db();
    let source = add_source(&conn, 1, "file:notes.txt");
    source_repo::add_source_version(&conn, &version(source, b"fetched bytes")).unwrap();
    assert_eq!(rows(&conn, "blob"), 0);
    assert_eq!(rows(&conn, "full_copy"), 0);
}

#[test]
fn identical_bytes_from_different_sources_are_distinct_versions() {
    let conn = db();
    let first = add_source(&conn, 1, "file:a.txt");
    let second = add_source(&conn, 2, "file:b.txt");
    let one = source_repo::add_source_version(&conn, &version(first, b"same bytes")).unwrap();
    let two = source_repo::add_source_version(&conn, &version(second, b"same bytes")).unwrap();

    assert_ne!(one.id, two.id);
    assert!(one.created && two.created);
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM source_version WHERE archive_hash = ?1",
            &[&BlobId::of(b"same bytes").as_str()]
        ),
        2
    );
}

#[test]
fn the_same_bytes_under_the_same_source_are_one_version() {
    let conn = db();
    let source = add_source(&conn, 1, "file:a.txt");
    let first = source_repo::add_source_version(&conn, &version(source, b"alpha")).unwrap();
    let again = source_repo::add_source_version(&conn, &version(source, b"alpha")).unwrap();
    assert_eq!(again.id, first.id);
    assert!(!again.created);
    assert_eq!(rows(&conn, "source_version"), 1);
}

#[test]
fn changed_content_adds_a_version_and_keeps_the_earlier_one() {
    let conn = db();
    let source = add_source(&conn, 1, "file:a.txt");
    let mut first = version(source, b"first state");
    first.retrieved_at = at(100);
    let one = source_repo::add_source_version(&conn, &first).unwrap();
    let mut second = version(source, b"second state");
    second.retrieved_at = at(200);
    let two = source_repo::add_source_version(&conn, &second).unwrap();

    assert_ne!(one.id, two.id);
    let versions = source_repo::versions_of(&conn, source).unwrap();
    assert_eq!(
        versions.iter().map(|v| v.id).collect::<Vec<_>>(),
        vec![one.id, two.id]
    );
}

#[test]
fn a_document_version_needs_a_byte_size_sqlite_can_hold() {
    let conn = db();
    let source = add_source(&conn, 1, "file:a.txt");
    let mut new = version(source, b"alpha");
    for size in [None, Some(u64::MAX)] {
        new.byte_size = size;
        let result = source_repo::add_source_version(&conn, &new);
        assert!(
            matches!(
                result,
                Err(StoreError::Invalid {
                    field: "byte size",
                    ..
                })
            ),
            "{size:?}: {result:?}"
        );
    }
    assert_eq!(rows(&conn, "source_version"), 0);
}

const COMMIT: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f001122334";

fn repository_version<'a>(
    source: SourceId,
    locator: &str,
    commit: &'a str,
) -> NewSourceVersion<'a> {
    NewSourceVersion {
        archive_hash: BlobId::of_repository_commit(locator, commit).unwrap(),
        byte_size: None,
        content_type: None,
        revision: Some(commit),
        ..version(source, b"")
    }
}

#[test]
fn a_repository_version_records_its_exact_commit_and_no_size() {
    let conn = db();
    let locator = "https://example.org/repo.git";
    let source = repository_source(&conn, 1, locator);
    let added =
        source_repo::add_source_version(&conn, &repository_version(source, locator, COMMIT))
            .unwrap();
    let stored = source_repo::source_version(&conn, added.id).unwrap();
    assert_eq!(stored.revision.as_deref(), Some(COMMIT));
    assert_eq!((stored.byte_size, stored.content_type), (None, None));
}

#[test]
fn a_repository_version_must_be_the_record_of_its_own_locator_and_commit() {
    let conn = db();
    let locator = "https://example.org/repo.git";
    let source = repository_source(&conn, 1, locator);
    let other_commit = "1f1e2d3c4b5a69788796a5b4c3d2e1f001122334";
    let wrong = [
        repository_version(source, "https://example.org/other.git", COMMIT),
        NewSourceVersion {
            revision: Some(other_commit),
            ..repository_version(source, locator, COMMIT)
        },
        NewSourceVersion {
            revision: None,
            ..repository_version(source, locator, COMMIT)
        },
        NewSourceVersion {
            revision: Some("main"),
            ..repository_version(source, locator, COMMIT)
        },
    ];
    for new in &wrong {
        assert!(
            source_repo::add_source_version(&conn, new).is_err(),
            "{new:?}"
        );
    }
    assert_eq!(rows(&conn, "source_version"), 0);
}

fn repository_source(conn: &Connection, n: u128, locator: &str) -> SourceId {
    let id = source_id(n);
    source_repo::add_source(
        conn,
        &NewSource {
            id,
            locator,
            kind: SourceKind::Primary,
            ty: SourceType::Repository,
            publisher_id: None,
            license: &unknown_license(),
            license_text_ref: None,
            keep_full_copy: false,
        },
    )
    .unwrap();
    id
}

#[test]
fn a_version_of_an_unknown_source_is_refused() {
    let conn = db();
    let result = source_repo::add_source_version(&conn, &version(source_id(404), b"orphan"));
    assert!(
        matches!(result, Err(StoreError::NotFound { what: "source", .. })),
        "{result:?}"
    );
}

// ---- full copies ----

#[test]
fn a_full_copy_is_kept_only_when_the_user_asked_for_one() {
    let conn = db();
    let source = add_source(&conn, 1, "file:a.txt");
    let added = source_repo::add_source_version(&conn, &version(source, b"alpha")).unwrap();
    let (_, original) = blob_of(b"alpha");

    let refused = full_copy(&conn, added.id, &original);
    assert!(
        matches!(
            refused,
            Err(StoreError::Invalid {
                field: "full copy",
                ..
            })
        ),
        "{refused:?}"
    );
    assert_eq!((rows(&conn, "full_copy"), rows(&conn, "blob")), (0, 0));
    assert_eq!(source_repo::full_copy(&conn, added.id).unwrap(), None);

    source_repo::set_keep_full_copy(&conn, source, true).unwrap();
    assert!(source_repo::source(&conn, source).unwrap().keep_full_copy);
    full_copy(&conn, added.id, &original).unwrap();
    let stored = source_repo::full_copy(&conn, added.id).unwrap().unwrap();
    assert_eq!(stored.original, BlobId::of(b"alpha"));
    assert_eq!(
        (stored.requested_at, stored.made_on_device.as_str()),
        (at(600_000), DEVICE)
    );
    assert!(stored.texts.is_empty());
}

// ---- ratings and chains ----

#[test]
fn ratings_keep_their_history_in_order() {
    let conn = db();
    let source = add_source(&conn, 1, "file:a.txt");
    let rule = Rating {
        level: Level::Unrated,
        at: at(100),
        set_by: RatedBy::Rule("unrated".into()),
        reasons: vec!["no published rule applies".into()],
    };
    source_repo::add_rating(&conn, uuid(1), source, &rule).unwrap();
    let user = user_rating(Level::High, "checked by hand", 200);
    source_repo::add_rating(&conn, uuid(2), source, &user).unwrap();

    let history = source_repo::ratings(&conn, source).unwrap();
    assert_eq!(history, vec![rule, user]);
    assert!(source_repo::add_rating(
        &conn,
        uuid(3),
        source_id(404),
        &user_rating(Level::Low, "x", 300)
    )
    .is_err());
}

#[test]
fn sources_that_rely_on_another_are_recorded_once() {
    let conn = db();
    let primary = add_source(&conn, 1, "file:primary.txt");
    let report = add_source(&conn, 2, "file:report.txt");
    source_repo::add_relies_on(&conn, report, primary).unwrap();
    source_repo::add_relies_on(&conn, report, primary).unwrap();
    assert_eq!(
        source_repo::relies_on(&conn, report).unwrap(),
        vec![primary]
    );
    assert!(source_repo::relies_on(&conn, primary).unwrap().is_empty());
    assert!(source_repo::add_relies_on(&conn, primary, primary).is_err());
}

// ---- where files are held ----

#[test]
fn a_device_records_where_it_holds_a_file_and_when_it_no_longer_does() {
    let conn = db();
    let source = add_kept_source(&conn, 1, "file:a.txt");
    let version = add_version(&conn, source, b"alpha");
    let hash = add_full_copy(&conn, version, b"alpha");

    assert_eq!(
        source_repo::blob_location(&conn, DEVICE, &hash).unwrap(),
        None
    );
    source_repo::record_blob_location(&conn, DEVICE, &hash, "al/pha").unwrap();
    let location = source_repo::blob_location(&conn, DEVICE, &hash)
        .unwrap()
        .unwrap();
    assert_eq!((location.path.as_str(), location.present), ("al/pha", true));
    assert_eq!(
        source_repo::blob_location(&conn, OTHER_DEVICE, &hash).unwrap(),
        None
    );

    source_repo::mark_blob_absent(&conn, DEVICE, &hash).unwrap();
    assert!(
        !source_repo::blob_location(&conn, DEVICE, &hash)
            .unwrap()
            .unwrap()
            .present
    );
    source_repo::record_blob_location(&conn, DEVICE, &hash, "al/pha").unwrap();
    assert!(
        source_repo::blob_location(&conn, DEVICE, &hash)
            .unwrap()
            .unwrap()
            .present
    );
}

#[test]
fn a_location_needs_a_registered_device_and_a_known_blob() {
    let conn = db();
    let source = add_kept_source(&conn, 1, "file:a.txt");
    let version = add_version(&conn, source, b"alpha");
    let hash = add_full_copy(&conn, version, b"alpha");
    assert!(source_repo::record_blob_location(&conn, UNKNOWN_DEVICE, &hash, "al/pha").is_err());
    assert!(
        source_repo::record_blob_location(&conn, DEVICE, &BlobId::of(b"never stored"), "x/y")
            .is_err()
    );
    assert!(source_repo::record_blob_location(&conn, DEVICE, &hash, "/absolute").is_err());
    assert_eq!(rows(&conn, "blob_location_no_sync"), 0);
}
