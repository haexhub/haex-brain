//! Two devices that rename, trash and restore pages offline (T184, SC-047): whichever syncs first,
//! both end with the same titles and the same trash, and no page is lost.

mod common;

use brain_core::ids::PageId;
use brain_store::db::Transactions;
use brain_store::wiki_repo;
use common::fixtures::*;
use common::page_versions::{add, add_wiki, save};
use common::replicas::{replica, sync};
use common::TestDb;

fn name(test: &TestDb, page: PageId, title: &str, seconds: i64) {
    test.write(|tx| wiki_repo::name_page(tx, page, title, at(seconds)))
        .unwrap();
}

fn trash(test: &TestDb, page: PageId, trashed: bool, seconds: i64) {
    test.write(|tx| wiki_repo::set_trashed(tx, page, trashed, at(seconds)))
        .unwrap();
}

/// Every page with its title and whether it is in the trash, by id.
fn pages(test: &TestDb) -> Vec<(PageId, String, bool)> {
    test.read(|db| {
        let mut pages = wiki_repo::pages_of_wiki(db, uuid(2))?;
        let trashed = wiki_repo::trashed_pages(db, None)?;
        pages.extend(trashed.into_iter().map(|trashed| trashed.page));
        pages.sort_by_key(|page| page.id);
        Ok::<_, brain_store::StoreError>(
            pages
                .into_iter()
                .map(|page| (page.id, page.title, page.trashed))
                .collect(),
        )
    })
    .unwrap()
}

fn title(test: &TestDb, page: PageId) -> String {
    test.read(|db| wiki_repo::page(db, page)).unwrap().title
}

/// Two devices that hold the pages "Faden" and "Seil", made different by `offline` and then
/// synchronised, once with each of them first. `check` sees both devices.
fn in_both_orders(
    offline: impl Fn(&TestDb, &TestDb, PageId, PageId),
    check: impl Fn(&TestDb, PageId, PageId),
) {
    for first_sends in [true, false] {
        let (one, other) = (replica("one"), replica("other"));
        add_wiki(&one, 1, 2, "Physik");
        let (thread, rope) = (add(&one, 2, "Faden"), add(&one, 2, "Seil"));
        sync(&one, &other);
        offline(&one, &other, thread, rope);
        let (from, to) = if first_sends {
            (&one, &other)
        } else {
            (&other, &one)
        };
        sync(from, to);
        sync(to, from);
        assert_eq!(pages(&one), pages(&other));
        for test in [&one, &other] {
            check(test, thread, rope);
        }
    }
}

#[test]
fn a_page_renamed_on_both_devices_has_the_later_title_and_both_lead_to_it() {
    in_both_orders(
        |one, other, thread, _| {
            name(one, thread, "Schnur", 10);
            name(other, thread, "Kordel", 20);
        },
        |test, thread, _| {
            assert_eq!(title(test, thread), "Kordel");
            for title in ["Faden", "Schnur", "Kordel"] {
                let found = test.read(|db| wiki_repo::find_page(db, uuid(2), title));
                assert_eq!(found.unwrap(), Some(thread), "{title}");
            }
        },
    );
}

#[test]
fn two_pages_given_one_title_both_stay_and_one_holds_it() {
    in_both_orders(
        |one, other, thread, rope| {
            name(one, thread, "Schnur", 10);
            name(other, rope, "Schnur", 20);
        },
        |test, thread, rope| {
            assert_eq!(title(test, thread), "Faden");
            assert_eq!(title(test, rope), "Schnur", "it got the title last");
        },
    );
}

#[test]
fn a_title_taken_again_on_one_device_does_not_undo_the_later_rename_on_the_other() {
    in_both_orders(
        |one, other, thread, rope| {
            name(one, thread, "Schnur", 10);
            name(other, rope, "Schnur", 20);
            name(other, rope, "Tau", 30);
            name(one, thread, "Kordel", 40);
            name(one, thread, "Schnur", 50);
        },
        |test, thread, rope| {
            assert_eq!(title(test, thread), "Schnur");
            assert_eq!(title(test, rope), "Tau");
            let found = test.read(|db| wiki_repo::find_page(db, uuid(2), "Schnur"));
            assert_eq!(found.unwrap(), Some(thread));
        },
    );
}

#[test]
fn a_title_belongs_to_the_page_created_with_it_on_another_device() {
    in_both_orders(
        |one, other, thread, rope| {
            name(one, thread, "Schnur", 10);
            save(one, rope, 1, &[], "An der [[Schnur]].").unwrap();
            add(other, 2, "Schnur");
        },
        |test, thread, rope| {
            let created = PageId::derive(uuid(2), "Schnur");
            assert_eq!(pages(test).len(), 3);
            assert_eq!(title(test, created), "Schnur");
            assert_eq!(title(test, thread), "Faden");
            let found = test.read(|db| wiki_repo::find_page(db, uuid(2), "Schnur"));
            assert_eq!(found.unwrap(), Some(created));
            let to = |page| test.read(|db| wiki_repo::backlinks(db, page)).unwrap();
            assert_eq!(to(created).len(), 1);
            assert_eq!(to(created)[0].page_id, rope);
            assert!(to(thread).is_empty());
        },
    );
}

#[test]
fn the_last_of_trash_and_restore_counts_and_an_edit_meanwhile_is_kept() {
    in_both_orders(
        |one, other, thread, rope| {
            trash(one, thread, true, 10);
            save(other, thread, 1, &[], "Neuer Text.").unwrap();
            name(other, thread, "Schnur", 15);
            trash(one, rope, true, 10);
            sync(one, other);
            trash(other, rope, false, 20);
        },
        |test, thread, rope| {
            assert!(test.read(|db| wiki_repo::page(db, thread)).unwrap().trashed);
            assert!(!test.read(|db| wiki_repo::page(db, rope)).unwrap().trashed);
            assert_eq!(title(test, thread), "Schnur");
            let text = test.read(|db| wiki_repo::current_text(db, thread)).unwrap();
            assert_eq!(text.unwrap().text.as_deref(), Some("Neuer Text."));
        },
    );
}

#[test]
fn a_page_in_the_trash_has_the_time_of_the_last_move_also_when_the_clock_stood_still() {
    in_both_orders(
        |one, other, thread, _| {
            trash(one, thread, true, 100);
            sync(one, other);
            trash(one, thread, false, 100);
            trash(other, thread, false, 200);
            trash(one, thread, true, 100);
        },
        |test, thread, _| {
            let trashed = test.read(|db| wiki_repo::trashed_pages(db, None)).unwrap();
            assert_eq!(trashed.len(), 1);
            assert_eq!((trashed[0].page.id, trashed[0].at), (thread, at(102)));
        },
    );
}

#[test]
fn claims_and_links_of_a_page_survive_a_rename_here_and_the_trash_there() {
    for first_sends in [true, false] {
        let (one, other) = (replica("one"), replica("other"));
        seed_wiki(&one);
        let version = seed_source(&one);
        let claim = add_structured_claim(&one, version, 1, 0.5);
        let (thread, page) = (add(&one, 2, "Faden"), page_id(PAGE));
        save(&one, page, 1, &[], "Am [[Faden]].").unwrap();
        sync(&one, &other);
        name(&one, thread, "Schnur", 10);
        trash(&other, page, true, 20);
        let both = if first_sends {
            [(&one, &other), (&other, &one)]
        } else {
            [(&other, &one), (&one, &other)]
        };
        both.iter().for_each(|(from, to)| sync(from, to));
        let claim = |test: &TestDb| test.read(|db| wiki_repo::claim(db, claim)).unwrap();
        let links = |test: &TestDb| test.read(|db| wiki_repo::backlinks(db, thread)).unwrap();
        for test in [&one, &other] {
            assert!(claim(test).resting);
            assert!(links(test).is_empty());
        }
        trash(&one, page, false, 30);
        both.iter().for_each(|(from, to)| sync(from, to));
        for test in [&one, &other] {
            assert!(claim(test).is_live());
            assert_eq!(links(test).len(), 1);
            assert_eq!(links(test)[0].page_id, page);
            assert_eq!(title(test, thread), "Schnur");
        }
    }
}
