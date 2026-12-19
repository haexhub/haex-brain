//! Permanent removal of history (T031, T050, T063g, FR-061, SC-006): an explicit owner action
//! that leaves `removed_content` rows, records the hashes of the full-copy files before the
//! full-copy rows go, deletes local files through `BlobPort`, and makes every reference read
//! "removed". No routine deletion exists.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::{BlobId, SourceVersionId};
use brain_core::intake::Content;
use brain_core::ports::BlobPort;
use brain_core::ports_fakes::{FixedClock, MemoryBlobs};
use brain_store::archive_report;
use brain_store::db::Raw;
use brain_store::history_removal::{
    dangling_references, remove_permanently, resolve, OwnerRemoval, Reference, RemovalTarget,
    RemovedKind,
};
use brain_store::source_repo;
use brain_store::wiki_repo::{self, Author, NewRevision, QuoteRef};
use brain_store::StoreError;
use common::fixtures::*;
use common::{count, read_both, rows, TestDb, DEVICE, OTHER_DEVICE};
use rusqlite::Connection;

struct World {
    conn: Connection,
    blobs: MemoryBlobs,
    version: SourceVersionId,
    hash: BlobId,
}

/// A claim citing a quote of a version whose full copy this device holds.
fn world() -> World {
    let (conn, version) = seeded();
    world_on(conn, version)
}

/// The data of [`world`] in a haex-crdt database, written through its plain connection.
fn world_crdt(name: &str) -> (TestDb, World) {
    let (test, conn, version) = seeded_crdt(name);
    (test, world_on(conn, version))
}

fn world_on(mut conn: Connection, version: SourceVersionId) -> World {
    add_structured_claim(&mut conn, version, 100, 0.5);
    source_repo::set_keep_full_copy(&conn, source_id(10), true).unwrap();
    add_full_copy(&conn, version, SOURCE_TEXT.as_bytes());
    let blobs = MemoryBlobs::new();
    let hash = blobs.put(SOURCE_TEXT.as_bytes()).unwrap();
    let clock = FixedClock::new(at(2_000_000));
    archive_report::file_added(&conn, DEVICE, &hash, "al/pha", &clock).unwrap();
    World {
        conn,
        blobs,
        version,
        hash,
    }
}

fn owner(reason: &str) -> OwnerRemoval<'_> {
    OwnerRemoval {
        actor: &Actor::User,
        reason,
        at: at(3_000_000),
    }
}

fn remove_version(
    w: &mut World,
    reason: &str,
) -> Result<brain_store::history_removal::RemovalOutcome, StoreError> {
    remove_permanently(
        &mut w.conn,
        &w.blobs,
        DEVICE,
        &owner(reason),
        RemovalTarget::SourceVersion(w.version),
    )
}

// ---- what a removal leaves ----

#[test]
fn removing_a_source_version_leaves_removal_rows_and_takes_the_history_rows() {
    let mut w = world();
    let quote_id = match &wiki_repo::quotes_of_claim(&mut Raw(&w.conn), claim_id(100)).unwrap()[0] {
        QuoteRef::Present(quote) => quote.id,
        other => panic!("{other:?}"),
    };
    let outcome = remove_version(&mut w, "license withdrawn").unwrap();

    for table in ["source_version", "source_extraction", "quote", "full_copy"] {
        assert_eq!(rows(&w.conn, table), 0, "{table}");
    }
    assert_eq!(rows(&w.conn, "claim_quote"), 1, "the claim still cites it");
    let extraction: String = w
        .conn
        .query_row(
            "SELECT id FROM removed_content WHERE kind = 'source_extraction'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let kinds: Vec<(String, String, String)> = w
        .conn
        .prepare("SELECT id, kind, reason FROM removed_content ORDER BY kind")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        kinds,
        vec![
            (
                quote_id.to_string(),
                "quote".to_owned(),
                "license withdrawn".to_owned()
            ),
            (
                extraction,
                "source_extraction".to_owned(),
                "license withdrawn".to_owned()
            ),
            (
                w.version.to_string(),
                "source_version".to_owned(),
                "license withdrawn".to_owned()
            ),
        ]
    );
    assert_eq!(outcome.removed.len(), 3);
    let removed_at: String = w
        .conn
        .query_row(
            "SELECT removed_at FROM removed_content WHERE kind = 'source_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(removed_at, brain_store::time::to_text(at(3_000_000)));
}

#[test]
fn the_full_copy_hashes_are_persisted_with_the_removal() {
    let mut w = world();
    remove_version(&mut w, "privacy").unwrap();
    let recorded: Vec<(String, String)> = w
        .conn
        .prepare("SELECT removed_content_id, sha256 FROM removed_content_blob")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(recorded, vec![(w.version.to_string(), w.hash.to_string())]);
    assert_eq!(
        rows(&w.conn, "blob"),
        1,
        "hash and size stay, never contents"
    );
}

#[test]
fn the_local_file_is_deleted_through_the_blob_port_and_the_report_follows() {
    let mut w = world();
    let outcome = remove_version(&mut w, "privacy").unwrap();
    assert!(!w.blobs.exists(&w.hash).unwrap());
    assert_eq!(outcome.files.deleted, vec![w.hash.clone()]);
    assert_eq!(rows(&w.conn, "blob_location_no_sync"), 0);
    let present: bool = w
        .conn
        .query_row(
            "SELECT present FROM archive_location_report WHERE sha256 = ?1",
            [w.hash.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!present, "the removal is reported");
}

#[test]
fn bytes_that_another_full_copy_still_holds_keep_their_file_and_hash_row() {
    let mut w = world();
    let other = add_kept_source(&w.conn, 11, "file:copy.txt");
    let kept = add_version(&w.conn, other, SOURCE_TEXT.as_bytes());
    add_full_copy(&w.conn, kept, SOURCE_TEXT.as_bytes());
    let outcome = remove_version(&mut w, "one source only").unwrap();

    assert!(
        w.blobs.exists(&w.hash).unwrap(),
        "the other version still needs the file"
    );
    assert_eq!(rows(&w.conn, "removed_content_blob"), 0);
    assert_eq!(outcome.files.kept, vec![w.hash.clone()]);
    assert_eq!(
        source_repo::full_copy(&mut Raw(&w.conn), kept)
            .unwrap()
            .unwrap()
            .original,
        w.hash
    );
    assert_eq!(rows(&w.conn, "blob_location_no_sync"), 1);
}

// ---- references read "removed" ----

#[test]
fn a_claim_that_cited_a_removed_quote_shows_it_as_removed() {
    let (test, mut w) = world_crdt("a-claim-that-cited");
    remove_version(&mut w, "license withdrawn").unwrap();

    let quotes = read_both!(test, |db| wiki_repo::quotes_of_claim(db, claim_id(100))).unwrap();
    assert_eq!(quotes.len(), 1);
    let QuoteRef::Removed(marker) = &quotes[0] else {
        panic!("the reference reads removed: {quotes:?}");
    };
    assert_eq!(marker.kind, "quote");
    assert_eq!(marker.reason, "license withdrawn");
    assert_eq!(marker.removed_at, at(3_000_000));
    // The claim itself and its history are still there.
    assert!(
        read_both!(test, |db| wiki_repo::current_revision(db, claim_id(100)))
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_reference_resolves_to_present_removed_or_missing() {
    let (test, mut w) = world_crdt("a-reference-resolves-to");
    let version = w.version.to_string();
    assert_eq!(
        read_both!(test, |db| resolve(db, RemovedKind::SourceVersion, &version)).unwrap(),
        Reference::Present
    );
    remove_version(&mut w, "x").unwrap();
    assert!(matches!(
        read_both!(test, |db| resolve(db, RemovedKind::SourceVersion, &version)).unwrap(),
        Reference::Removed(marker) if marker.id == version && marker.kind == "source_version"
    ));
    assert_eq!(
        read_both!(test, |db| resolve(
            db,
            RemovedKind::SourceVersion,
            "never-existed"
        ))
        .unwrap(),
        Reference::Missing
    );
}

#[test]
fn no_reference_dangles_after_a_removal() {
    let (test, mut w) = world_crdt("no-reference-dangles-after");
    assert!(read_both!(test, |db| dangling_references(db))
        .unwrap()
        .is_empty());
    remove_version(&mut w, "x").unwrap();
    assert!(read_both!(test, |db| dangling_references(db))
        .unwrap()
        .is_empty());
}

#[test]
fn a_reference_that_is_neither_stored_nor_removed_is_reported_as_dangling() {
    let (test, w) = world_crdt("a-reference-that-is");
    // A row that arrived without its target and without a removal record.
    w.conn
        .execute(
            "INSERT INTO claim_quote (id, claim_id, quote_id) VALUES (?1 || 'ghost', ?1, 'ghost')",
            [claim_id(100).to_string()],
        )
        .unwrap();
    let dangling = read_both!(test, |db| dangling_references(db)).unwrap();
    assert_eq!(dangling.len(), 1);
    assert_eq!(
        (
            dangling[0].table,
            dangling[0].column,
            dangling[0].id.as_str()
        ),
        ("claim_quote", "quote_id", "ghost")
    );
    assert!(matches!(
        read_both!(test, |db| wiki_repo::quotes_of_claim(db, claim_id(100))),
        Err(StoreError::Corrupt { .. })
    ));
}

#[test]
fn a_proposal_cannot_cite_a_removed_source_version() {
    let mut w = world();
    remove_version(&mut w, "x").unwrap();
    let again = integrated(
        w.version,
        draft(w.version, 101, Content::Structured(pendulum_length())),
        &[],
    );
    let error = record(&mut w.conn, 7, &again).unwrap_err();
    assert!(
        matches!(
            error,
            StoreError::Removed {
                what: "source version",
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(rows(&w.conn, "claim"), 1);
}

// ---- earlier wiki states ----

fn with_two_revisions(w: &mut World) -> (uuid::Uuid, uuid::Uuid) {
    let first = wiki_repo::current_revision(&mut Raw(&w.conn), claim_id(100))
        .unwrap()
        .unwrap();
    let content = Content::Structured(pendulum(0.5));
    wiki_repo::append_revision(
        &w.conn,
        units(),
        &NewRevision {
            id: uuid(9_000),
            claim_id: claim_id(100),
            parent: Some(first.id),
            content: &content,
            author: Author::Code {
                rule: "unit-normalised".into(),
            },
            reason: "normalised",
            at: at(2_500_000),
        },
    )
    .unwrap();
    (first.id, uuid(9_000))
}

#[test]
fn an_earlier_revision_can_be_removed_and_its_child_then_points_at_a_removed_revision() {
    let mut w = world();
    let (first, second) = with_two_revisions(&mut w);
    let outcome = remove_permanently(
        &mut w.conn,
        &w.blobs,
        DEVICE,
        &owner("contained a personal name"),
        RemovalTarget::ClaimRevision(first),
    )
    .unwrap();
    assert_eq!(outcome.removed.len(), 1);

    assert_eq!(
        rows(&w.conn, "claim_revision"),
        2,
        "the removed revision keeps only content-free ancestry"
    );
    assert_eq!(
        rows(&w.conn, "structured_value"),
        1,
        "its value went with it"
    );
    let current = wiki_repo::current_revision(&mut Raw(&w.conn), claim_id(100))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, second);
    assert_eq!(current.parent, Some(first));
    assert!(matches!(
        resolve(&mut Raw(&w.conn), RemovedKind::ClaimRevision, &first.to_string()).unwrap(),
        Reference::Removed(marker) if marker.reason == "contained a personal name"
    ));
    assert!(dangling_references(&mut Raw(&w.conn)).unwrap().is_empty());
}

#[test]
fn the_current_revision_cannot_be_removed() {
    let mut w = world();
    let (_, second) = with_two_revisions(&mut w);
    let result = remove_permanently(
        &mut w.conn,
        &w.blobs,
        DEVICE,
        &owner("x"),
        RemovalTarget::ClaimRevision(second),
    );
    assert!(
        matches!(
            result,
            Err(StoreError::Invalid {
                field: "target",
                ..
            })
        ),
        "{result:?}"
    );
    assert_eq!(rows(&w.conn, "claim_revision"), 2);
    assert_eq!(rows(&w.conn, "removed_content"), 0);
}

// ---- explicit owner action only ----

#[test]
fn only_the_owner_may_remove_and_a_refusal_changes_nothing() {
    let mut w = world();
    let agent = Actor::agent("helper", AccessLevel::ReadPropose).unwrap();
    let assistant = Actor::Assistant {
        model_identity_id: brain_core::ids::ModelIdentityId::from_uuid(uuid(77)),
    };
    for actor in [&agent, &assistant] {
        let request = OwnerRemoval {
            actor,
            reason: "x",
            at: at(3_000_000),
        };
        let result = remove_permanently(
            &mut w.conn,
            &w.blobs,
            DEVICE,
            &request,
            RemovalTarget::SourceVersion(w.version),
        );
        assert!(matches!(result, Err(StoreError::NotOwner)), "{result:?}");
    }
    assert_eq!(rows(&w.conn, "source_version"), 1);
    assert_eq!(rows(&w.conn, "removed_content"), 0);
    assert!(w.blobs.exists(&w.hash).unwrap());
}

#[test]
fn a_removal_needs_a_reason() {
    let mut w = world();
    for reason in ["", "   "] {
        assert!(remove_version(&mut w, reason).is_err());
    }
    assert_eq!(rows(&w.conn, "source_version"), 1);
}

#[test]
fn an_unknown_target_changes_nothing_and_leaves_the_file_alone() {
    let mut w = world();
    let unknown = SourceVersionId::from_uuid(uuid(404));
    let result = remove_permanently(
        &mut w.conn,
        &w.blobs,
        DEVICE,
        &owner("x"),
        RemovalTarget::SourceVersion(unknown),
    );
    assert!(
        matches!(result, Err(StoreError::NotFound { .. })),
        "{result:?}"
    );
    assert_eq!(rows(&w.conn, "removed_content"), 0);
    assert!(w.blobs.exists(&w.hash).unwrap());
}

#[test]
fn removing_the_same_version_twice_is_refused() {
    let mut w = world();
    remove_version(&mut w, "x").unwrap();
    assert!(matches!(
        remove_version(&mut w, "again"),
        Err(StoreError::Removed { .. })
    ));
    assert_eq!(
        count(
            &w.conn,
            "SELECT count(*) FROM removed_content WHERE kind = 'source_version'",
            &[]
        ),
        1
    );
}

#[test]
fn another_device_report_is_not_touched_by_this_removal() {
    let mut w = world();
    w.conn
        .execute(
            "INSERT INTO archive_location_report (id, sha256, vault_device_uuid, present, checked_at) VALUES (?1 || ?2, ?1, ?2, 1, '2026-01-01T00:00:00Z')",
            [w.hash.as_str(), OTHER_DEVICE],
        )
        .unwrap();
    remove_version(&mut w, "x").unwrap();
    let present: bool = w
        .conn
        .query_row(
            "SELECT present FROM archive_location_report WHERE vault_device_uuid = ?1",
            [OTHER_DEVICE],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        present,
        "that device updates its own report when it applies the removal"
    );
}
