//! The prose index (T152, FR-042, FR-105): the head texts of the pages are indexed per device, a
//! device that is not registered cannot hold an index, results come back in a fixed order, a
//! conflict is searchable by every head and a version that stopped being a head drops out.

mod common;

use brain_core::ids::PageId;
use brain_store::db::Transactions;
use brain_store::page_fts;
use brain_store::StoreError;
use common::fixtures::*;
use common::page_versions::save;
use common::{read_both, test_db, TestDb, DEVICE, OTHER_DEVICE, UNKNOWN_DEVICE};

fn wiki() -> TestDb {
    let test = test_db();
    seed_wiki(&test);
    test
}

fn rebuild(test: &TestDb, device: &str) -> usize {
    test.write(|tx| page_fts::rebuild(tx, device)).unwrap()
}

fn reindex(test: &TestDb, device: &str, page: PageId) {
    test.write(|tx| page_fts::reindex_page(tx, device, page))
        .unwrap();
}

fn hits(test: &TestDb, device: &str, query: &str) -> Vec<PageId> {
    let hits = read_both!(test, |db| page_fts::search(db, device, query, 20).unwrap());
    hits.into_iter().map(|hit| hit.page_id).collect()
}

#[test]
fn rebuild_indexes_the_head_text_of_every_page_with_prose_on_one_device() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Das Pendel schwingt.").unwrap();
    save(
        &test,
        page_id(PAGE),
        2,
        &[1],
        "Das Pendel schwingt harmonisch.",
    )
    .unwrap();
    save(&test, page_id(FRAME), 3, &[], "Einheiten des SI.").unwrap();

    assert_eq!(rebuild(&test, DEVICE), 2);

    assert_eq!(hits(&test, DEVICE, "harmonisch"), vec![page_id(PAGE)]);
    assert!(
        hits(&test, DEVICE, "schwingt harmonisch").len() == 1,
        "every word must match"
    );
    assert!(
        hits(&test, OTHER_DEVICE, "Pendel").is_empty(),
        "another device has its own index"
    );
    assert_eq!(rebuild(&test, DEVICE), 2, "repeating gives the same index");
    assert_eq!(test.rows("page_fts_no_sync"), 2);
}

#[test]
fn only_the_head_text_is_searchable_not_an_earlier_version() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Erste Fassung über Resonanz.").unwrap();
    save(
        &test,
        page_id(PAGE),
        2,
        &[1],
        "Zweite Fassung über Dämpfung.",
    )
    .unwrap();
    rebuild(&test, DEVICE);

    assert_eq!(hits(&test, DEVICE, "Dämpfung"), vec![page_id(PAGE)]);
    assert!(hits(&test, DEVICE, "Resonanz").is_empty());
}

#[test]
fn rebuilding_one_device_leaves_the_index_of_another_alone() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Das Pendel schwingt.").unwrap();
    rebuild(&test, DEVICE);
    rebuild(&test, OTHER_DEVICE);
    save(&test, page_id(PAGE), 2, &[1], "Das Pendel steht still.").unwrap();

    rebuild(&test, DEVICE);

    assert_eq!(hits(&test, DEVICE, "still"), vec![page_id(PAGE)]);
    assert!(hits(&test, OTHER_DEVICE, "still").is_empty());
    assert_eq!(hits(&test, OTHER_DEVICE, "schwingt"), vec![page_id(PAGE)]);
}

#[test]
fn a_device_that_is_not_registered_cannot_hold_an_index() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Das Pendel schwingt.").unwrap();

    let rebuilt = test.write(|tx| page_fts::rebuild(tx, UNKNOWN_DEVICE));
    assert!(
        matches!(rebuilt, Err(StoreError::NotFound { what: "device", .. })),
        "{rebuilt:?}"
    );
    assert!(test
        .write(|tx| page_fts::reindex_page(tx, UNKNOWN_DEVICE, page_id(PAGE)))
        .is_err());
    assert_eq!(test.rows("page_fts_no_sync"), 0);
}

#[test]
fn reindexing_one_page_replaces_its_entry_and_ignores_a_page_without_versions() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Das Pendel schwingt.").unwrap();
    rebuild(&test, DEVICE);
    save(&test, page_id(PAGE), 2, &[1], "Das Pendel ruht.").unwrap();
    save(&test, page_id(FRAME), 3, &[], "Einheiten.").unwrap();

    reindex(&test, DEVICE, page_id(PAGE));
    reindex(&test, DEVICE, page_id(FRAME));

    assert_eq!(hits(&test, DEVICE, "ruht"), vec![page_id(PAGE)]);
    assert!(hits(&test, DEVICE, "schwingt").is_empty());
    assert_eq!(hits(&test, DEVICE, "Einheiten"), vec![page_id(FRAME)]);
    assert_eq!(test.rows("page_fts_no_sync"), 2, "one entry per page");

    reindex(&test, DEVICE, page_id(9_999));
    assert_eq!(
        test.rows("page_fts_no_sync"),
        2,
        "a page without prose has no entry"
    );
}

#[test]
fn equal_matches_come_back_in_a_fixed_order_by_page_id() {
    let test = wiki();
    save(&test, page_id(FRAME), 1, &[], "Gleicher Text.").unwrap();
    save(&test, page_id(PAGE), 2, &[], "Gleicher Text.").unwrap();
    rebuild(&test, DEVICE);

    let order = hits(&test, DEVICE, "gleicher");

    assert_eq!(order, vec![page_id(PAGE), page_id(FRAME)], "200 before 201");
    assert_eq!(order, hits(&test, DEVICE, "gleicher"));
}

#[test]
fn a_conflict_is_searchable_by_every_head_and_found_once() {
    let test = wiki();
    let page = page_id(PAGE);
    save(&test, page, 1, &[], "Ausgang.").unwrap();
    save(&test, page, 2, &[1], "Zweig über Kopplung.").unwrap();
    save(&test, page, 3, &[1], "Zweig über Dämpfung.").unwrap();
    rebuild(&test, DEVICE);

    assert_eq!(hits(&test, DEVICE, "Kopplung"), vec![page]);
    assert_eq!(hits(&test, DEVICE, "Dämpfung"), vec![page]);
    assert_eq!(
        hits(&test, DEVICE, "Zweig"),
        vec![page],
        "once, not once per head"
    );
    assert_eq!(test.rows("page_fts_no_sync"), 1);
}

#[test]
fn a_version_that_stopped_being_a_head_drops_out_after_the_merge() {
    let test = wiki();
    let page = page_id(PAGE);
    save(&test, page, 1, &[], "Ausgang.").unwrap();
    save(&test, page, 2, &[1], "Zweig über Kopplung.").unwrap();
    save(&test, page, 3, &[1], "Zweig über Dämpfung.").unwrap();
    rebuild(&test, DEVICE);

    save(&test, page, 4, &[2, 3], "Zusammengeführt.").unwrap();
    reindex(&test, DEVICE, page);

    assert!(hits(&test, DEVICE, "Kopplung").is_empty());
    assert!(hits(&test, DEVICE, "Dämpfung").is_empty());
    assert_eq!(hits(&test, DEVICE, "Zusammengeführt"), vec![page]);
}

#[test]
fn a_query_with_operators_or_no_words_is_safe() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Das Pendel schwingt.").unwrap();
    rebuild(&test, DEVICE);

    assert!(hits(&test, DEVICE, "").is_empty());
    assert!(hits(&test, DEVICE, "   ").is_empty());
    assert!(hits(&test, DEVICE, "\"").is_empty());
    assert!(
        hits(&test, DEVICE, "pendel OR unbekannt").is_empty(),
        "OR is a word, all words must match"
    );
    let limited = test
        .read(|db| page_fts::search(db, DEVICE, "pendel", 0))
        .unwrap();
    assert!(limited.is_empty());
}
