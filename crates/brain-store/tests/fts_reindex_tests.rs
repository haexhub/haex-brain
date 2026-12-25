//! Review regressions for reindexing one claim: the old entry is replaced as a whole or not at
//! all, and it commits or rolls back with the host's transaction.

mod common;

use brain_core::ids::ClaimId;
use brain_core::intake::Content;
use brain_store::db::Transactions;
use brain_store::fts;
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::{TestDb, DEVICE};

/// A free-text claim whose index holds "alpha beta" while its current revision says something
/// else (`later`).
fn stale_index(later: &str) -> (TestDb, ClaimId) {
    let (test, version) = seeded();
    let claim = add_free_text_claim(&test, version, 100, "alpha beta");
    test.write(|tx| fts::rebuild(tx, DEVICE)).unwrap();
    let first = test
        .read(|db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap();
    let content = Content::FreeText(later.to_owned());
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id: uuid(9_000),
                claim_id: claim,
                parent: Some(first.id),
                content: &content,
                position: first.position.as_ref(),
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "edit",
                at: at(2_000_000),
            },
        )
    })
    .unwrap();
    (test, claim)
}

fn found(test: &TestDb, query: &str) -> usize {
    test.read(|db| fts::search(db, DEVICE, query, 20))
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
    let (test, claim) = stale_index(&big);
    // Failure injection goes past haex-crdt, which allows no such pragma (research R17).
    let max_pages = |pages: Option<i64>| {
        test.db
            .with_connection(|conn| {
                let pages = match pages {
                    Some(pages) => pages,
                    None => conn.query_row("PRAGMA page_count", [], |row| row.get(0))?,
                };
                Ok(conn.pragma_update(None, "max_page_count", pages)?)
            })
            .unwrap()
    };
    max_pages(None);

    let result = test.write(|tx| fts::reindex_claim(tx, DEVICE, claim));

    let error = result.expect_err("the entry does not fit");
    assert!(
        error.to_string().contains("full"),
        "the cause is reported, not a follow-up error: {error}"
    );
    assert_eq!(
        found(&test, "alpha"),
        1,
        "the previous entry is still there"
    );
    assert_eq!(found(&test, "wort7"), 0);

    // Once there is room, a retry replaces the entry.
    max_pages(Some(1_000_000));
    test.write(|tx| fts::reindex_claim(tx, DEVICE, claim))
        .unwrap();
    assert_eq!(found(&test, "alpha"), 0);
    assert_eq!(found(&test, "wort7"), 1);
}

#[test]
fn a_reindex_commits_or_rolls_back_with_the_host_transaction() {
    let (test, claim) = stale_index("gamma delta");

    let rolled_back = test.write(|tx| -> Result<(), StoreError> {
        fts::reindex_claim(tx, DEVICE, claim)?;
        let seen = fts::search(tx, DEVICE, "gamma", 20)?.len();
        assert_eq!(seen, 1, "the transaction sees its own work");
        Err(StoreError::Invalid {
            field: "test",
            reason: "the host rolls back".into(),
        })
    });
    assert!(rolled_back.is_err());
    assert_eq!(
        found(&test, "alpha"),
        1,
        "a rolled-back reindex changes nothing"
    );
    assert_eq!(found(&test, "gamma"), 0);

    test.write(|tx| fts::reindex_claim(tx, DEVICE, claim))
        .unwrap();
    assert_eq!(found(&test, "alpha"), 0);
    assert_eq!(found(&test, "gamma"), 1);
}
