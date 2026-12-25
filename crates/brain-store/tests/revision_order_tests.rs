//! The order of claim revisions is the order of their times, not of the text of their times: the
//! text of a time orders by date only while the year has four digits, so a revision stamped in
//! the year 10000 would otherwise rank before one of 9999. The current revision, the history and
//! the structured lookup all follow the decoded time.

mod common;

use brain_core::claim::Atom;
use brain_core::intake::Content;
use brain_core::ports::Timestamp;
use brain_store::db::Transactions;
use brain_store::fts;
use brain_store::wiki_repo::{self, Author, NewRevision};
use common::fixtures::*;
use common::{read_both, TestDb};
use uuid::Uuid;

const END_OF_9999: i64 = 253_402_300_799;
const START_OF_10000: i64 = 253_402_300_800;

fn fork(test: &TestDb, claim: u128, id: u128, parent: Uuid, mass: f64, seconds: i64) {
    let content = Content::Structured(pendulum(mass));
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id: uuid(id),
                claim_id: claim_id(claim),
                parent: Some(parent),
                content: &content,
                position: None,
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "edit",
                at: Timestamp::from_unix_seconds(seconds),
            },
        )
    })
    .unwrap();
}

/// A claim whose first revision is from now and which two edits of it, in the years 9999 and
/// 10000, forked.
fn forked_claim() -> (TestDb, Uuid) {
    let (test, version) = seeded();
    add_structured_claim(&test, version, 100, 0.5);
    let first = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    fork(&test, 100, 9_001, first.id, 0.6, END_OF_9999);
    fork(&test, 100, 9_002, first.id, 0.7, START_OF_10000);
    (test, first.id)
}

#[test]
fn the_history_is_in_the_order_of_the_times_past_year_9999() {
    let (test, first) = forked_claim();
    let history = test
        .read(|db| wiki_repo::revisions(db, claim_id(100)))
        .unwrap();
    let ids: Vec<Uuid> = history.iter().map(|revision| revision.id).collect();
    assert_eq!(ids, vec![first, uuid(9_001), uuid(9_002)]);
}

#[test]
fn the_current_revision_is_the_latest_by_time_past_year_9999() {
    let (test, _) = forked_claim();
    let current = read_both!(test, |db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, uuid(9_002));
}

#[test]
fn the_structured_lookup_judges_the_same_current_revision() {
    let (test, _) = forked_claim();
    let found = read_both!(test, |db| fts::lookup_structured(
        db,
        &Atom::Surface("pendel".into()),
        Some(&Atom::Term("mass".into()))
    ))
    .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].claim_id, claim_id(100));
    assert_eq!(found[0].revision_id, uuid(9_002));
}
