//! Review regressions for reindexing one claim: the old entry is replaced as a whole or not at
//! all, and a transaction of the caller stays the caller's.

mod common;

use brain_core::ids::ClaimId;
use brain_core::intake::Content;
use brain_store::db::Raw;
use brain_store::fts;
use brain_store::wiki_repo::{self, Author, NewRevision};
use common::fixtures::*;
use common::DEVICE;
use rusqlite::Connection;

/// A free-text claim whose index holds "alpha beta" while its current revision says something
/// else (`later`).
fn stale_index(later: &str) -> (Connection, ClaimId) {
    let (mut conn, version) = seeded();
    let claim = add_free_text_claim(&mut conn, version, 100, "alpha beta");
    fts::rebuild(&mut conn, DEVICE).unwrap();
    let first = wiki_repo::current_revision(&mut Raw(&conn), claim)
        .unwrap()
        .unwrap();
    let content = Content::FreeText(later.to_owned());
    wiki_repo::append_revision(
        &conn,
        units(),
        &NewRevision {
            id: uuid(9_000),
            claim_id: claim,
            parent: Some(first.id),
            content: &content,
            author: Author::Code {
                rule: "edit".into(),
            },
            reason: "edit",
            at: at(2_000_000),
        },
    )
    .unwrap();
    (conn, claim)
}

fn found(conn: &Connection, query: &str) -> usize {
    fts::search(&mut Raw(conn), DEVICE, query, 20)
        .unwrap()
        .len()
}

#[test]
fn a_failing_insert_keeps_the_previous_index_entry() {
    // Enough text that the new entry needs pages the database may no longer grow by.
    let big = (0..40_000)
        .map(|n| format!("wort{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    let (conn, claim) = stale_index(&big);
    let pages: i64 = conn
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    conn.pragma_update(None, "max_page_count", pages).unwrap();

    let result = fts::reindex_claim(&conn, DEVICE, claim);

    let error = result.expect_err("the entry does not fit");
    assert!(
        error.to_string().contains("full"),
        "the cause is reported, not a follow-up error: {error}"
    );
    assert_eq!(
        found(&conn, "alpha"),
        1,
        "the previous entry is still there"
    );
    assert_eq!(found(&conn, "wort7"), 0);

    // Once there is room, a retry replaces the entry.
    conn.pragma_update(None, "max_page_count", 1_000_000)
        .unwrap();
    fts::reindex_claim(&conn, DEVICE, claim).unwrap();
    assert_eq!(found(&conn, "alpha"), 0);
    assert_eq!(found(&conn, "wort7"), 1);
}

#[test]
fn reindexing_inside_a_caller_transaction_leaves_the_commit_to_the_caller() {
    let (mut conn, claim) = stale_index("gamma delta");

    let tx = conn.transaction().unwrap();
    fts::reindex_claim(&tx, DEVICE, claim).unwrap();
    assert_eq!(found(&tx, "gamma"), 1, "the caller sees its own work");
    tx.rollback().unwrap();

    assert_eq!(
        found(&conn, "alpha"),
        1,
        "a rolled-back reindex changes nothing"
    );
    assert_eq!(found(&conn, "gamma"), 0);

    let tx = conn.transaction().unwrap();
    fts::reindex_claim(&tx, DEVICE, claim).unwrap();
    tx.commit().unwrap();
    assert_eq!(found(&conn, "alpha"), 0);
    assert_eq!(found(&conn, "gamma"), 1);
}
