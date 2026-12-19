//! Review regressions for writing revisions: the revision row and its structured value commit
//! together, and the id of a permanently removed revision is never written again (FR-061).

mod common;

use brain_core::actor::Actor;
use brain_core::intake::Content;
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Raw;
use brain_store::history_removal::{
    remove_permanently, resolve, OwnerRemoval, Reference, RemovalTarget, RemovedKind,
};
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::{rows, DEVICE};
use rusqlite::{
    hooks::{AuthAction, Authorization, TransactionOperation},
    Connection,
};
use uuid::Uuid;

fn append(
    conn: &Connection,
    claim: u128,
    id: Uuid,
    parent: Uuid,
    mass: f64,
) -> Result<(), StoreError> {
    let content = Content::Structured(pendulum(mass));
    wiki_repo::append_revision(
        conn,
        units(),
        &NewRevision {
            id,
            claim_id: claim_id(claim),
            parent: Some(parent),
            content: &content,
            author: Author::Code {
                rule: "edit".into(),
            },
            reason: "edit",
            at: at(2_000_000),
        },
    )
}

fn deny_savepoint_rollback(context: rusqlite::hooks::AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Savepoint {
            operation: TransactionOperation::Rollback,
            ..
        } => Authorization::Deny,
        _ => Authorization::Allow,
    }
}

// ---- the revision and its structured value commit together ----

#[test]
fn a_failing_structured_value_write_leaves_no_half_written_revision_on_an_autocommit_connection() {
    let (mut conn, version) = seeded();
    add_structured_claim(&mut conn, version, 100, 0.5);
    let first = wiki_repo::current_revision(&mut Raw(&conn), claim_id(100))
        .unwrap()
        .unwrap();
    // A failure in the second write that the first one cannot foresee.
    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_structured BEFORE INSERT ON structured_value
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    )
    .unwrap();

    assert!(append(&conn, 100, uuid(9_000), first.id, 0.6).is_err());

    assert_eq!(
        rows(&conn, "claim_revision"),
        1,
        "no revision without its value"
    );
    let current = wiki_repo::current_revision(&mut Raw(&conn), claim_id(100))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, first.id, "the claim still reads");
    assert_eq!(
        wiki_repo::revisions(&mut Raw(&conn), claim_id(100))
            .unwrap()
            .len(),
        1
    );

    // A retry meets no leftover of the failed attempt.
    conn.execute_batch("DROP TRIGGER fail_structured").unwrap();
    append(&conn, 100, uuid(9_000), first.id, 0.6).unwrap();
    let current = wiki_repo::current_revision(&mut Raw(&conn), claim_id(100))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, uuid(9_000));
}

#[test]
fn a_failing_write_inside_a_caller_transaction_keeps_the_callers_other_work() {
    let (mut conn, version) = seeded();
    add_structured_claim(&mut conn, version, 100, 0.5);
    let first = wiki_repo::current_revision(&mut Raw(&conn), claim_id(100))
        .unwrap()
        .unwrap();
    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_structured BEFORE INSERT ON structured_value
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    )
    .unwrap();

    let tx = conn.transaction().unwrap();
    tx.execute(
        "UPDATE claim SET recheck = 1 WHERE id = ?1",
        [claim_id(100).to_string()],
    )
    .unwrap();
    assert!(append(&tx, 100, uuid(9_000), first.id, 0.6).is_err());
    tx.commit().unwrap();

    assert_eq!(rows(&conn, "claim_revision"), 1);
    assert_eq!(
        common::count(&conn, "SELECT recheck FROM claim", &[]),
        1,
        "the savepoint undoes only the failed revision, not the caller's transaction"
    );
}

#[test]
fn a_failed_savepoint_rollback_falls_back_to_rolling_back_its_own_transaction() {
    let (mut conn, version) = seeded();
    add_structured_claim(&mut conn, version, 100, 0.5);
    let first = wiki_repo::current_revision(&mut Raw(&conn), claim_id(100))
        .unwrap()
        .unwrap();
    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_structured BEFORE INSERT ON structured_value
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    )
    .unwrap();
    conn.authorizer(Some(deny_savepoint_rollback)).unwrap();

    let error = append(&conn, 100, uuid(9_000), first.id, 0.6).unwrap_err();

    assert!(error.to_string().contains("disk full"), "{error}");
    assert!(
        conn.is_autocommit(),
        "the failed write leaves no transaction open"
    );
    assert_eq!(rows(&conn, "claim_revision"), 1);
    let current = wiki_repo::current_revision(&mut Raw(&conn), claim_id(100))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, first.id);
}

// ---- the id of a removed revision can not be written again ----

#[test]
fn a_removed_revision_id_is_refused_when_its_original_write_is_replayed() {
    let (mut conn, version) = seeded();
    add_structured_claim(&mut conn, version, 100, 0.5);
    let first = wiki_repo::current_revision(&mut Raw(&conn), claim_id(100))
        .unwrap()
        .unwrap();
    let (second, third) = (uuid(9_001), uuid(9_002));
    append(&conn, 100, second, first.id, 0.6).unwrap();
    append(&conn, 100, third, second, 0.7).unwrap();
    remove_permanently(
        &mut conn,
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

    let replay = append(&conn, 100, second, first.id, 0.6);

    assert!(
        matches!(replay, Err(StoreError::Removed { .. })),
        "{replay:?}"
    );
    assert!(matches!(
        resolve(
            &mut Raw(&conn),
            RemovedKind::ClaimRevision,
            &second.to_string()
        )
        .unwrap(),
        Reference::Removed(_)
    ));
    assert_eq!(rows(&conn, "structured_value"), 2, "no content came back");
    let removed_text: Option<String> = conn
        .query_row(
            "SELECT text FROM claim_revision WHERE id = ?1",
            [second.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(removed_text, None);

    // A fresh id is still fine.
    append(&conn, 100, uuid(9_003), third, 0.8).unwrap();
}
