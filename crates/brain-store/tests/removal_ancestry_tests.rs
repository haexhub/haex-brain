//! Review regressions for permanent removal (FR-061, SC-006): a removed revision keeps its
//! content-free ancestry, so earlier revisions stay removable and never come back as current, and
//! a removed source version can never be imported again.

mod common;

use brain_core::actor::Actor;
use brain_core::claim::Atom;
use brain_core::ids::{BlobId, ClaimId, SourceVersionId};
use brain_core::intake::Content;
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Raw;
use brain_store::fts;
use brain_store::history_removal::{
    dangling_references, remove_permanently, resolve, OwnerRemoval, Reference, RemovalTarget,
    RemovedKind,
};
use brain_store::source_repo::{self, NewSourceVersion};
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::{failure, rows, DEVICE};
use rusqlite::Connection;
use uuid::Uuid;

/// A claim with the revision chain A -> B -> C (three different masses).
struct Chain {
    conn: Connection,
    claim: ClaimId,
    a: Uuid,
    b: Uuid,
    c: Uuid,
}

fn chain(b_at: i64, c_at: i64) -> Chain {
    let (mut conn, version) = seeded();
    let claim = add_structured_claim(&mut conn, version, 100, 0.5);
    let a = wiki_repo::current_revision(&mut Raw(&conn), claim)
        .unwrap()
        .unwrap()
        .id;
    let (b, c) = (uuid(9_001), uuid(9_002));
    for (id, parent, mass, seconds) in [(b, a, 0.6, b_at), (c, b, 0.7, c_at)] {
        append(&conn, claim, id, parent, mass, seconds);
    }
    Chain {
        conn,
        claim,
        a,
        b,
        c,
    }
}

fn append(conn: &Connection, claim: ClaimId, id: Uuid, parent: Uuid, mass: f64, seconds: i64) {
    try_append(conn, claim, id, parent, mass, seconds).unwrap();
}

fn try_append(
    conn: &Connection,
    claim: ClaimId,
    id: Uuid,
    parent: Uuid,
    mass: f64,
    seconds: i64,
) -> Result<(), StoreError> {
    let content = Content::Structured(pendulum(mass));
    wiki_repo::append_revision(
        conn,
        units(),
        &NewRevision {
            id,
            claim_id: claim,
            parent: Some(parent),
            content: &content,
            author: Author::Code {
                rule: "edit".into(),
            },
            reason: "edit",
            at: at(seconds),
        },
    )
}

fn remove_revision(conn: &mut Connection, id: Uuid) -> Result<(), StoreError> {
    remove_permanently(
        conn,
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

fn pendulum_lookup(conn: &Connection) -> Vec<(ClaimId, Uuid)> {
    fts::lookup_structured(&mut Raw(conn), &Atom::Surface("Pendel".into()), None)
        .unwrap()
        .into_iter()
        .map(|hit| (hit.claim_id, hit.revision_id))
        .collect()
}

// ---- a removed revision does not bring its ancestor back as current ----

#[test]
fn removing_an_intermediate_revision_does_not_make_its_parent_current_for_the_lookup() {
    let mut chain = chain(2_000_000, 3_000_000);
    assert_eq!(pendulum_lookup(&chain.conn), vec![(chain.claim, chain.c)]);

    remove_revision(&mut chain.conn, chain.b).unwrap();

    assert_eq!(
        pendulum_lookup(&chain.conn),
        vec![(chain.claim, chain.c)],
        "A is superseded by B and must stay superseded after B's content is gone"
    );
}

#[test]
fn removing_an_intermediate_revision_does_not_change_the_current_revision() {
    // A sorts after C by time; only the ancestry says that A is not current.
    let mut chain = chain(500, 600);
    let current = wiki_repo::current_revision(&mut Raw(&chain.conn), chain.claim)
        .unwrap()
        .unwrap();
    assert_eq!(current.id, chain.c);

    remove_revision(&mut chain.conn, chain.b).unwrap();

    let current = wiki_repo::current_revision(&mut Raw(&chain.conn), chain.claim)
        .unwrap()
        .unwrap();
    assert_eq!(current.id, chain.c);
    assert_eq!(pendulum_lookup(&chain.conn), vec![(chain.claim, chain.c)]);
}

#[test]
fn the_removed_revision_is_gone_from_the_history_but_not_from_the_ancestry() {
    let mut chain = chain(2_000_000, 3_000_000);
    remove_revision(&mut chain.conn, chain.b).unwrap();

    let history: Vec<Uuid> = wiki_repo::revisions(&mut Raw(&chain.conn), chain.claim)
        .unwrap()
        .into_iter()
        .map(|revision| revision.id)
        .collect();
    assert_eq!(history, vec![chain.a, chain.c]);
    let (text, key, parent): (Option<String>, String, Option<String>) = chain
        .conn
        .query_row(
            "SELECT text, duplicate_key, parent_revision_id FROM claim_revision WHERE id = ?1",
            [chain.b.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!((text, key), (None, String::new()), "no content is kept");
    assert_eq!(parent, Some(chain.a.to_string()), "the ancestry is kept");
    assert_eq!(rows(&chain.conn, "structured_value"), 2);
}

// ---- earlier revisions stay removable ----

#[test]
fn an_earlier_revision_stays_removable_after_its_child_was_removed() {
    let mut chain = chain(2_000_000, 3_000_000);
    remove_revision(&mut chain.conn, chain.b).unwrap();

    remove_revision(&mut chain.conn, chain.a).unwrap();

    assert_eq!(rows(&chain.conn, "removed_content"), 2);
    assert!(dangling_references(&mut Raw(&chain.conn))
        .unwrap()
        .is_empty());
    let current = wiki_repo::current_revision(&mut Raw(&chain.conn), chain.claim)
        .unwrap()
        .unwrap();
    assert_eq!(current.id, chain.c);
    assert!(
        remove_revision(&mut chain.conn, chain.c).is_err(),
        "the current revision stays protected"
    );
}

#[test]
fn the_order_of_removals_does_not_matter() {
    let mut chain = chain(2_000_000, 3_000_000);
    remove_revision(&mut chain.conn, chain.a).unwrap();
    remove_revision(&mut chain.conn, chain.b).unwrap();
    assert_eq!(rows(&chain.conn, "removed_content"), 2);
    assert!(matches!(
        remove_revision(&mut chain.conn, chain.c),
        Err(StoreError::Invalid {
            field: "target",
            ..
        })
    ));
    assert_eq!(pendulum_lookup(&chain.conn), vec![(chain.claim, chain.c)]);
}

// ---- a removed source version can not return ----

fn remove_version(conn: &mut Connection, version: SourceVersionId) {
    remove_permanently(
        conn,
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

fn import(conn: &Connection, bytes: &[u8]) -> Result<SourceVersionId, StoreError> {
    source_repo::add_source_version(
        conn,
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
    .map(|added| added.id)
}

#[test]
fn re_importing_the_removed_bytes_is_refused_and_the_reference_stays_removed() {
    let (mut conn, version) = seeded();
    remove_version(&mut conn, version);

    let result = import(&conn, SOURCE_TEXT.as_bytes());

    assert!(
        matches!(result, Err(StoreError::Removed { .. })),
        "{result:?}"
    );
    assert_eq!(rows(&conn, "source_version"), 0);
    assert!(matches!(
        resolve(
            &mut Raw(&conn),
            RemovedKind::SourceVersion,
            &version.to_string()
        )
        .unwrap(),
        Reference::Removed(_)
    ));
    // Other bytes of the same source are a different version and stay importable.
    assert!(import(&conn, b"other bytes").is_ok());
}

#[test]
fn the_schema_refuses_a_removed_source_version_id_even_for_a_raw_insert() {
    let (mut conn, version) = seeded();
    conn.execute_batch("CREATE TEMP TABLE kept AS SELECT * FROM source_version")
        .unwrap();
    remove_version(&mut conn, version);

    let message = failure(&conn, "INSERT INTO source_version SELECT * FROM kept", &[]);

    assert!(message.contains("permanently removed"), "{message}");
    assert_eq!(rows(&conn, "source_version"), 0);
}
