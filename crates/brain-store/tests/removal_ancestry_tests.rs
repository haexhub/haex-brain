//! Review regressions for permanent removal (FR-061, SC-006): a removed revision keeps its
//! content-free ancestry, so earlier revisions stay removable and never come back as current, and
//! a removed source version can never be imported again.

mod common;

use brain_core::actor::Actor;
use brain_core::claim::Atom;
use brain_core::ids::{BlobId, ClaimId, SourceVersionId};
use brain_core::intake::Content;
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Transactions;
use brain_store::fts;
use brain_store::history_removal::{
    dangling_references, remove_permanently, resolve, OwnerRemoval, Reference, RemovalTarget,
    RemovedKind,
};
use brain_store::source_repo::{self, NewSourceVersion};
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::{TestDb, DEVICE};
use uuid::Uuid;

/// A claim with the revision chain A -> B -> C (three different masses).
struct Chain {
    test: TestDb,
    claim: ClaimId,
    a: Uuid,
    b: Uuid,
    c: Uuid,
}

fn chain(b_at: i64, c_at: i64) -> Chain {
    let (test, version) = seeded();
    let claim = add_structured_claim(&test, version, 100, 0.5);
    let a = test
        .read(|db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap()
        .id;
    let (b, c) = (uuid(9_001), uuid(9_002));
    for (id, parent, mass, seconds) in [(b, a, 0.6, b_at), (c, b, 0.7, c_at)] {
        append(&test, claim, id, parent, mass, seconds);
    }
    Chain {
        test,
        claim,
        a,
        b,
        c,
    }
}

fn append(test: &TestDb, claim: ClaimId, id: Uuid, parent: Uuid, mass: f64, seconds: i64) {
    try_append(test, claim, id, parent, mass, seconds).unwrap();
}

fn try_append(
    test: &TestDb,
    claim: ClaimId,
    id: Uuid,
    parent: Uuid,
    mass: f64,
    seconds: i64,
) -> Result<(), StoreError> {
    let content = Content::Structured(pendulum(mass));
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id,
                claim_id: claim,
                parent: Some(parent),
                content: &content,
                position: None,
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "edit",
                at: at(seconds),
            },
        )
    })
}

fn remove_revision(test: &TestDb, id: Uuid) -> Result<(), StoreError> {
    remove_permanently(
        test,
        &MemoryBlobs::new(),
        DEVICE,
        &OwnerRemoval {
            actor: &Actor::User,
            reason: "personal data",
            at: at(9_000_000),
        },
        RemovalTarget::ClaimRevision(id),
    )
    .map(|_| ())
}

fn pendulum_lookup(test: &TestDb) -> Vec<(ClaimId, Uuid)> {
    test.read(|db| fts::lookup_structured(db, &Atom::Surface("Pendel".into()), None))
        .unwrap()
        .into_iter()
        .map(|hit| (hit.claim_id, hit.revision_id))
        .collect()
}

// ---- a removed revision does not bring its ancestor back as current ----

#[test]
fn removing_an_intermediate_revision_does_not_make_its_parent_current_for_the_lookup() {
    let chain = chain(2_000_000, 3_000_000);
    assert_eq!(pendulum_lookup(&chain.test), vec![(chain.claim, chain.c)]);

    remove_revision(&chain.test, chain.b).unwrap();

    assert_eq!(
        pendulum_lookup(&chain.test),
        vec![(chain.claim, chain.c)],
        "A is superseded by B and must stay superseded after B's content is gone"
    );
}

#[test]
fn removing_an_intermediate_revision_does_not_change_the_current_revision() {
    // A sorts after C by time; only the ancestry says that A is not current.
    let chain = chain(500, 600);
    let current = chain
        .test
        .read(|db| wiki_repo::current_revision(db, chain.claim))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, chain.c);

    remove_revision(&chain.test, chain.b).unwrap();

    let current = chain
        .test
        .read(|db| wiki_repo::current_revision(db, chain.claim))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, chain.c);
    assert_eq!(pendulum_lookup(&chain.test), vec![(chain.claim, chain.c)]);
}

#[test]
fn the_removed_revision_is_gone_from_the_history_but_not_from_the_ancestry() {
    let chain = chain(2_000_000, 3_000_000);
    remove_revision(&chain.test, chain.b).unwrap();

    let history: Vec<Uuid> = chain
        .test
        .read(|db| wiki_repo::revisions(db, chain.claim))
        .unwrap()
        .into_iter()
        .map(|revision| revision.id)
        .collect();
    assert_eq!(history, vec![chain.a, chain.c]);
    let (text, key, parent): (Option<String>, String, Option<String>) = chain.test.row(
        "SELECT text, duplicate_key, parent_revision_id FROM claim_revision WHERE id = ?1",
        &[&chain.b.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    );
    assert_eq!((text, key), (None, String::new()), "no content is kept");
    assert_eq!(parent, Some(chain.a.to_string()), "the ancestry is kept");
    assert_eq!(chain.test.rows("structured_value"), 2);
}

// ---- earlier revisions stay removable ----

#[test]
fn an_earlier_revision_stays_removable_after_its_child_was_removed() {
    let chain = chain(2_000_000, 3_000_000);
    remove_revision(&chain.test, chain.b).unwrap();

    remove_revision(&chain.test, chain.a).unwrap();

    assert_eq!(chain.test.rows("removed_content"), 2);
    assert!(chain
        .test
        .read(|db| dangling_references(db))
        .unwrap()
        .is_empty());
    let current = chain
        .test
        .read(|db| wiki_repo::current_revision(db, chain.claim))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, chain.c);
    assert!(
        remove_revision(&chain.test, chain.c).is_err(),
        "the current revision stays protected"
    );
}

#[test]
fn the_order_of_removals_does_not_matter() {
    let chain = chain(2_000_000, 3_000_000);
    remove_revision(&chain.test, chain.a).unwrap();
    remove_revision(&chain.test, chain.b).unwrap();
    assert_eq!(chain.test.rows("removed_content"), 2);
    assert!(matches!(
        remove_revision(&chain.test, chain.c),
        Err(StoreError::Invalid {
            field: "target",
            ..
        })
    ));
    assert_eq!(pendulum_lookup(&chain.test), vec![(chain.claim, chain.c)]);
}

// ---- a removed source version can not return ----

fn remove_version(test: &TestDb, version: SourceVersionId) {
    remove_permanently(
        test,
        &MemoryBlobs::new(),
        DEVICE,
        &OwnerRemoval {
            actor: &Actor::User,
            reason: "wrong book",
            at: at(9_000_000),
        },
        RemovalTarget::SourceVersion(version),
    )
    .unwrap();
}

fn import(test: &TestDb, bytes: &[u8]) -> Result<SourceVersionId, StoreError> {
    test.write(|tx| {
        source_repo::add_source_version(
            tx,
            &NewSourceVersion {
                source_id: source_id(10),
                archive_hash: BlobId::of(bytes),
                byte_size: Some(bytes.len() as u64),
                content_type: None,
                retrieved_at: at(500_000),
                retrieved_from: "file:notes.txt",
                acquired_on_device: DEVICE,
                revision: None,
                page_count: None,
            },
        )
    })
    .map(|added| added.id)
}

#[test]
fn re_importing_the_removed_bytes_is_refused_and_the_reference_stays_removed() {
    let (test, version) = seeded();
    remove_version(&test, version);

    let result = import(&test, SOURCE_TEXT.as_bytes());

    assert!(
        matches!(result, Err(StoreError::Removed { .. })),
        "{result:?}"
    );
    assert_eq!(test.rows("source_version"), 0);
    assert!(matches!(
        test.read(|db| resolve(db, RemovedKind::SourceVersion, &version.to_string()))
            .unwrap(),
        Reference::Removed(_)
    ));
    // Other bytes of the same source are a different version and stay importable.
    assert!(import(&test, b"other bytes").is_ok());
}

#[test]
fn the_schema_refuses_a_removed_source_version_id_even_for_a_raw_insert() {
    let (test, version) = seeded();
    // A raw copy and insert go past haex-crdt, which refuses both (research R17).
    let raw = |sql: &str| {
        test.db
            .with_connection(|conn| Ok(conn.execute_batch(sql).map_err(|e| e.to_string())))
            .unwrap()
    };
    raw("CREATE TEMP TABLE kept AS SELECT * FROM source_version").unwrap();
    remove_version(&test, version);

    let message = raw("INSERT INTO source_version SELECT * FROM kept").unwrap_err();

    assert!(message.contains("permanently removed"), "{message}");
    assert_eq!(test.rows("source_version"), 0);
}
