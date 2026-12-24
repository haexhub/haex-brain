//! Review regressions for writing revisions: the revision row and its structured value commit
//! together with the host's transaction, and the id of a permanently removed revision is never
//! written again (FR-061).

mod common;

use brain_core::actor::Actor;
use brain_core::intake::Content;
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Transactions;
use brain_store::history_removal::{
    remove_permanently, resolve, OwnerRemoval, Reference, RemovalTarget, RemovedKind,
};
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::{TestDb, DEVICE};
use uuid::Uuid;

fn append(test: &TestDb, claim: u128, id: Uuid, parent: Uuid, mass: f64) -> Result<(), StoreError> {
    let content = Content::Structured(pendulum(mass));
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id,
                claim_id: claim_id(claim),
                parent: Some(parent),
                content: &content,
                position: None,
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "edit",
                at: at(2_000_000),
            },
        )
    })
}

/// Makes every insert of a structured value fail, a failure the revision write before it cannot
/// foresee; injected past haex-crdt, which takes no trigger from brain (research R17).
fn fail_structured_values(test: &TestDb, fail: bool) {
    let sql = if fail {
        "CREATE TEMP TRIGGER fail_structured BEFORE INSERT ON structured_value
         BEGIN SELECT RAISE(ABORT, 'disk full'); END"
    } else {
        "DROP TRIGGER fail_structured"
    };
    test.db
        .with_connection(|conn| Ok(conn.execute_batch(sql)?))
        .unwrap();
}

// ---- the revision and its structured value commit together ----

#[test]
fn a_failing_structured_value_write_leaves_no_half_written_revision() {
    let (test, version) = seeded();
    add_structured_claim(&test, version, 100, 0.5);
    let first = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    fail_structured_values(&test, true);

    assert!(append(&test, 100, uuid(9_000), first.id, 0.6).is_err());

    assert_eq!(
        test.rows("claim_revision"),
        1,
        "no revision without its value"
    );
    let current = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, first.id, "the claim still reads");
    assert_eq!(
        test.read(|db| wiki_repo::revisions(db, claim_id(100)))
            .unwrap()
            .len(),
        1
    );

    // A retry meets no leftover of the failed attempt.
    fail_structured_values(&test, false);
    append(&test, 100, uuid(9_000), first.id, 0.6).unwrap();
    let current = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, uuid(9_000));
}

#[test]
fn a_failing_write_rolls_back_the_whole_host_transaction() {
    let (test, version) = seeded();
    add_structured_claim(&test, version, 100, 0.5);
    let first = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    fail_structured_values(&test, true);

    let content = Content::Structured(pendulum(0.6));
    let result = test.write(|tx| -> Result<(), StoreError> {
        wiki_repo::set_recheck(tx, claim_id(100), true)?;
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id: uuid(9_000),
                claim_id: claim_id(100),
                parent: Some(first.id),
                content: &content,
                position: None,
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "edit",
                at: at(2_000_000),
            },
        )
    });

    assert!(result.is_err());
    assert_eq!(test.rows("claim_revision"), 1);
    assert_eq!(
        test.count("SELECT recheck FROM claim", &[]),
        0,
        "nothing of the failed transaction stays; brain keeps no savepoint inside it"
    );
}

// ---- the id of a removed revision can not be written again ----

#[test]
fn a_removed_revision_id_is_refused_when_its_original_write_is_replayed() {
    let (test, version) = seeded();
    add_structured_claim(&test, version, 100, 0.5);
    let first = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    let (second, third) = (uuid(9_001), uuid(9_002));
    append(&test, 100, second, first.id, 0.6).unwrap();
    append(&test, 100, third, second, 0.7).unwrap();
    remove_permanently(
        &test,
        &MemoryBlobs::new(),
        DEVICE,
        &OwnerRemoval {
            actor: &Actor::User,
            reason: "personal data",
            at: at(9_000_000),
        },
        RemovalTarget::ClaimRevision(second),
    )
    .unwrap();

    let replay = append(&test, 100, second, first.id, 0.6);

    assert!(
        matches!(replay, Err(StoreError::Removed { .. })),
        "{replay:?}"
    );
    assert!(matches!(
        test.read(|db| resolve(db, RemovedKind::ClaimRevision, &second.to_string()))
            .unwrap(),
        Reference::Removed(_)
    ));
    assert_eq!(test.rows("structured_value"), 2, "no content came back");
    let removed_text: Option<String> = test.one(
        "SELECT text FROM claim_revision WHERE id = ?1",
        &[&second.to_string()],
    );
    assert_eq!(removed_text, None);

    // A fresh id is still fine.
    append(&test, 100, uuid(9_003), third, 0.8).unwrap();
}
