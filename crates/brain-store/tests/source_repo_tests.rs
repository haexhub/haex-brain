//! The source repository: sources with their license, versions derived from source and archived
//! bytes, shared blob rows, rating history and blob locations (T030, T048, FR-007, FR-008).

mod common;

use brain_core::credibility::{Level, RatedBy, Rating};
use brain_core::ids::{BlobId, SourceVersionId};
use brain_core::package::license::{KnownLicense, LicenseStatus};
use brain_store::source_repo::{
    self, NewSource, NewSourceVersion, SourceKind, SourceType, StoredBlob,
};
use brain_store::StoreError;
use common::fixtures::*;
use common::{count, db, rows, DEVICE, OTHER_DEVICE, UNKNOWN_DEVICE};

fn version<'a>(
    source: brain_core::ids::SourceId,
    original: StoredBlob,
    text: Option<StoredBlob>,
) -> NewSourceVersion<'a> {
    NewSourceVersion {
        source_id: source,
        original,
        text,
        retrieved_at: at(500_000),
        retrieved_from: "https://example.org/a",
        acquired_on_device: DEVICE,
        revision: None,
        extractor_version: None,
    }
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
fn a_version_id_is_derived_from_the_source_and_the_archived_bytes() {
    let conn = db();
    let source = add_source(&conn, 1, "file:notes.txt");
    let (hash, original) = blob_of(b"alpha");
    let added = source_repo::add_source_version(&conn, &version(source, original, None)).unwrap();
    assert!(added.created);
    assert_eq!(added.id, SourceVersionId::derive(&source, &hash));

    let stored = source_repo::source_version(&conn, added.id).unwrap();
    assert_eq!(stored.source_id, source);
    assert_eq!(stored.archive_hash, hash);
    assert_eq!(stored.original_blob, hash);
    assert_eq!(stored.text_blob, None);
    assert_eq!(stored.retrieved_at, at(500_000));
    assert_eq!(stored.retrieved_from, "https://example.org/a");
    assert_eq!(stored.acquired_on_device, DEVICE);
}

#[test]
fn identical_bytes_from_different_sources_are_distinct_versions_sharing_one_blob_row() {
    let conn = db();
    let first = add_source(&conn, 1, "file:a.txt");
    let second = add_source(&conn, 2, "file:b.txt");
    let (hash, blob) = blob_of(b"same bytes");
    let one = source_repo::add_source_version(&conn, &version(first, blob.clone(), None)).unwrap();
    let two = source_repo::add_source_version(&conn, &version(second, blob, None)).unwrap();

    assert_ne!(one.id, two.id);
    assert!(one.created && two.created);
    assert_eq!(rows(&conn, "source_version"), 2);
    assert_eq!(rows(&conn, "blob"), 1);
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM source_version WHERE archive_hash = ?1",
            &[&hash.as_str()]
        ),
        2
    );
}

#[test]
fn the_same_bytes_under_the_same_source_are_one_version() {
    let conn = db();
    let source = add_source(&conn, 1, "file:a.txt");
    let (_, blob) = blob_of(b"alpha");
    let first =
        source_repo::add_source_version(&conn, &version(source, blob.clone(), None)).unwrap();
    let again = source_repo::add_source_version(&conn, &version(source, blob, None)).unwrap();
    assert_eq!(again.id, first.id);
    assert!(!again.created);
    assert_eq!(rows(&conn, "source_version"), 1);
}

#[test]
fn changed_content_adds_a_version_and_keeps_the_earlier_one() {
    let conn = db();
    let source = add_source(&conn, 1, "file:a.txt");
    let (_, old) = blob_of(b"first state");
    let mut first = version(source, old, None);
    first.retrieved_at = at(100);
    let one = source_repo::add_source_version(&conn, &first).unwrap();
    let (_, new) = blob_of(b"second state");
    let mut second = version(source, new, None);
    second.retrieved_at = at(200);
    let two = source_repo::add_source_version(&conn, &second).unwrap();

    assert_ne!(one.id, two.id);
    let versions = source_repo::versions_of(&conn, source).unwrap();
    assert_eq!(
        versions.iter().map(|v| v.id).collect::<Vec<_>>(),
        vec![one.id, two.id]
    );
    assert_eq!(rows(&conn, "blob"), 2);
}

#[test]
fn a_pdf_keeps_both_its_original_and_its_extracted_text() {
    let conn = db();
    let source = add_source(&conn, 1, "file:paper.pdf");
    let (pdf_hash, pdf) = blob_of(b"%PDF-1.7 ...");
    let (text_hash, text) = blob_of("Extrahierter Text".as_bytes());
    let mut new = version(source, pdf, Some(text));
    new.extractor_version = Some("pdf-extract/0.12");
    let added = source_repo::add_source_version(&conn, &new).unwrap();
    let stored = source_repo::source_version(&conn, added.id).unwrap();
    assert_eq!(stored.original_blob, pdf_hash);
    assert_eq!(stored.text_blob, Some(text_hash));
    assert_eq!(
        stored.extractor_version.as_deref(),
        Some("pdf-extract/0.12")
    );
    assert_eq!(rows(&conn, "blob"), 2);
}

#[test]
fn a_repository_version_records_its_exact_revision() {
    let conn = db();
    let source = add_source(&conn, 1, "https://example.org/repo.git");
    let (_, blob) = blob_of(b"tree");
    let mut new = version(source, blob, None);
    new.revision = Some("0f1e2d3c4b5a69788796a5b4c3d2e1f001122334");
    let added = source_repo::add_source_version(&conn, &new).unwrap();
    let stored = source_repo::source_version(&conn, added.id).unwrap();
    assert_eq!(
        stored.revision.as_deref(),
        Some("0f1e2d3c4b5a69788796a5b4c3d2e1f001122334")
    );
}

#[test]
fn a_version_of_an_unknown_source_is_refused_and_leaves_no_blob_behind() {
    let conn = db();
    let (_, blob) = blob_of(b"orphan");
    let result = source_repo::add_source_version(&conn, &version(source_id(404), blob, None));
    assert!(result.is_err());
    assert_eq!(rows(&conn, "blob"), 0);
}

#[test]
fn a_blob_hash_with_two_sizes_is_refused() {
    let conn = db();
    let source = add_source(&conn, 1, "file:a.txt");
    let (hash, _) = blob_of(b"alpha");
    let wrong = StoredBlob {
        hash: hash.clone(),
        size: 999,
    };
    let (_, right) = blob_of(b"alpha");
    source_repo::add_source_version(&conn, &version(source, right, None)).unwrap();
    let other = add_source(&conn, 2, "file:b.txt");
    let result = source_repo::add_source_version(&conn, &version(other, wrong, None));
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
    assert_eq!(rows(&conn, "source_version"), 1);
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
    let source = add_source(&conn, 1, "file:a.txt");
    let (hash, blob) = blob_of(b"alpha");
    source_repo::add_source_version(&conn, &version(source, blob, None)).unwrap();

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
    let source = add_source(&conn, 1, "file:a.txt");
    let (hash, blob) = blob_of(b"alpha");
    source_repo::add_source_version(&conn, &version(source, blob, None)).unwrap();
    assert!(source_repo::record_blob_location(&conn, UNKNOWN_DEVICE, &hash, "al/pha").is_err());
    assert!(
        source_repo::record_blob_location(&conn, DEVICE, &BlobId::of(b"never stored"), "x/y")
            .is_err()
    );
    assert!(source_repo::record_blob_location(&conn, DEVICE, &hash, "/absolute").is_err());
    assert_eq!(rows(&conn, "blob_location_no_sync"), 0);
}
