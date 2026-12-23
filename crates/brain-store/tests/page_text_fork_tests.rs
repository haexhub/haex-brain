//! A fork of a page text on two replicas (T149, FR-109, SC-043): two versions with the same parent
//! made on two devices are both kept after the sync, the page reports two heads, and a version
//! that names both ends the conflict. haex-crdt's own engine and trigger checks of the migration
//! run in `crdt_engine_tests.rs` and `crdt_compat_tests.rs`.

mod common;

use brain_store::db::Transactions;
use brain_store::wiki_repo;
use common::crdt::synced_tables;
use common::fixtures::*;
use common::page_versions::{heads, save, version_id, versions};
use common::{TestDb, DEVICE, OTHER_DEVICE};
use haex_crdt::ScanFilters;

fn replica(name: &str) -> TestDb {
    TestDb::with_devices(name, &[DEVICE, OTHER_DEVICE])
}

/// Sends every change `from` made to `to`, as the vault's sync does between two devices.
fn sync(from: &TestDb, to: &TestDb) {
    let mut changes = Vec::new();
    for table in synced_tables() {
        changes.extend(
            from.db
                .scan_table_for_local_changes(&table, None, ScanFilters::default())
                .unwrap(),
        );
    }
    let outcome = to.db.apply_remote_changes(changes).unwrap();
    assert!(
        outcome.report.applied > 0 || outcome.report.skipped_stale > 0,
        "{outcome:?}"
    );
}

/// Two replicas that share one wiki with the page `PAGE` and its first version `1`.
fn replicas() -> (TestDb, TestDb) {
    let (a, b) = (replica("fork-a"), replica("fork-b"));
    seed_wiki(&a);
    sync(&a, &b);
    save(&a, page_id(PAGE), 1, &[], "Ausgangstext.").unwrap();
    sync(&a, &b);
    assert_eq!(heads(&b, page_id(PAGE)), vec![version_id(1)]);
    (a, b)
}

#[test]
fn two_edits_of_one_version_on_two_replicas_give_two_heads_and_lose_neither() {
    let (a, b) = replicas();
    let page = page_id(PAGE);
    save(&a, page, 2, &[1], "Text von A, mit [[Resonanz]].").unwrap();
    save(&b, page, 3, &[1], "Text von B, mit #notiz.").unwrap();

    sync(&a, &b);
    sync(&b, &a);

    for replica in [&a, &b] {
        let mut ids = heads(replica, page);
        ids.sort();
        assert_eq!(ids, vec![version_id(2), version_id(3)]);
        let texts: Vec<_> = versions(replica, page)
            .into_iter()
            .filter_map(|version| version.text)
            .collect();
        assert!(texts.contains(&"Text von A, mit [[Resonanz]].".to_owned()));
        assert!(texts.contains(&"Text von B, mit #notiz.".to_owned()));
        assert_eq!(
            replica.rows("page_version_link"),
            1,
            "A's derived row came along"
        );
        assert_eq!(
            replica.rows("page_version_tag"),
            1,
            "B's derived row came along"
        );
        assert_eq!(replica.rows("page_version_parent"), 2);
    }
}

#[test]
fn a_version_that_names_both_heads_clears_the_conflict_on_both_replicas() {
    let (a, b) = replicas();
    let page = page_id(PAGE);
    save(&a, page, 2, &[1], "Text von A.").unwrap();
    save(&b, page, 3, &[1], "Text von B.").unwrap();
    sync(&a, &b);
    sync(&b, &a);
    assert_eq!(heads(&a, page).len(), 2);

    save(&a, page, 4, &[2, 3], "Zusammengeführt.").unwrap();
    sync(&a, &b);

    assert_eq!(heads(&a, page), vec![version_id(4)]);
    assert_eq!(heads(&b, page), vec![version_id(4)]);
    let current = b
        .read(|db| wiki_repo::current_text(db, page))
        .unwrap()
        .unwrap();
    assert_eq!(current.parents, vec![version_id(2), version_id(3)]);
}

#[test]
fn syncing_twice_changes_nothing() {
    let (a, b) = replicas();
    let page = page_id(PAGE);
    save(&a, page, 2, &[1], "Text von A.").unwrap();
    sync(&a, &b);
    let before = (b.rows("page_version"), b.rows("page_version_parent"));

    sync(&a, &b);

    assert_eq!(
        before,
        (b.rows("page_version"), b.rows("page_version_parent"))
    );
}
