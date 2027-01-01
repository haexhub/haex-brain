//! A page that was renamed or moved to the trash (T184, FR-115, FR-116): titles, links, the graph,
//! tags, search and claims follow, and no row of a page, a text or a claim changes.

mod common;

use brain_core::ids::PageId;
use brain_core::intake::Content;
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, StoredPage};
use brain_store::{fts, page_fts};
use common::fixtures::*;
use common::page_versions::{add, save, versions, wiki};
use common::{read_both, TestDb, DEVICE};

fn name(test: &TestDb, page: PageId, title: &str, seconds: i64) {
    test.write(|tx| wiki_repo::name_page(tx, page, title, at(seconds)))
        .unwrap();
}

fn trash(test: &TestDb, page: PageId, trashed: bool, seconds: i64) {
    test.write(|tx| wiki_repo::set_trashed(tx, page, trashed, at(seconds)))
        .unwrap();
}

fn page(test: &TestDb, id: PageId) -> StoredPage {
    read_both!(test, |db| wiki_repo::page(db, id).unwrap())
}

fn titles(test: &TestDb) -> Vec<String> {
    let pages = read_both!(test, |db| wiki_repo::pages_of_wiki(db, uuid(2)).unwrap());
    pages.into_iter().map(|page| page.title).collect()
}

fn find(test: &TestDb, title: &str) -> Option<PageId> {
    read_both!(test, |db| wiki_repo::find_page(db, uuid(2), title).unwrap())
}

fn backlinks(test: &TestDb, page: PageId) -> Vec<PageId> {
    let links = read_both!(test, |db| wiki_repo::backlinks(db, page).unwrap());
    links.into_iter().map(|link| link.page_id).collect()
}

fn edges(test: &TestDb) -> Vec<(PageId, PageId)> {
    let graph = read_both!(test, |db| wiki_repo::graph_edges(db, Some(uuid(2)))
        .unwrap());
    let edges = graph.page_edges.into_iter();
    edges.map(|edge| (edge.from, edge.to)).collect()
}

fn found(test: &TestDb, words: &str) -> Vec<PageId> {
    let hits = read_both!(test, |db| page_fts::search(db, DEVICE, words, 10).unwrap());
    hits.into_iter().map(|hit| hit.page_id).collect()
}

#[test]
fn a_renamed_page_has_the_new_title_and_every_title_leads_to_it() {
    let test = wiki();
    let thread = add(&test, 2, "Faden");
    add(&test, 2, "Pendel");
    name(&test, thread, "Schnur", 10);
    name(&test, thread, "Abc", 20);
    assert_eq!(page(&test, thread).title, "Abc");
    assert_eq!(titles(&test), ["Abc", "Pendel"], "listed by the new title");
    for title in ["Faden", "Schnur", "Abc"] {
        assert_eq!(find(&test, title), Some(thread), "{title}");
    }
    assert_eq!(find(&test, "Seil"), None);
}

#[test]
fn a_page_can_get_an_earlier_title_back_and_the_last_rename_counts_when_the_clock_went_back() {
    let test = wiki();
    let thread = add(&test, 2, "Faden");
    name(&test, thread, "Schnur", 1_000);
    name(&test, thread, "Faden", 10);
    assert_eq!(page(&test, thread).title, "Faden");
    name(&test, thread, "Schnur", 10);
    assert_eq!(page(&test, thread).title, "Schnur");
    assert_eq!(test.rows("page_name"), 3, "every rename is kept");
}

#[test]
fn links_written_before_and_after_a_rename_reach_the_page_and_no_text_changes() {
    let test = wiki();
    let (thread, old, new, early) = (
        add(&test, 2, "Faden"),
        add(&test, 2, "Alt"),
        add(&test, 2, "Neu"),
        add(&test, 2, "Vorher"),
    );
    save(&test, old, 1, &[], "Am [[Faden]].").unwrap();
    save(&test, early, 2, &[], "An der [[Schnur]].").unwrap();
    assert_eq!(backlinks(&test, thread), [old], "no page is called Schnur");
    name(&test, thread, "Schnur", 10);
    save(&test, new, 3, &[], "An der [[Schnur]] und am [[Faden]].").unwrap();
    let mut expected = vec![old, early, new];
    expected.sort();
    assert_eq!(backlinks(&test, thread), expected);
    let to_thread: Vec<_> = expected.iter().map(|from| (*from, thread)).collect();
    assert_eq!(edges(&test), to_thread, "one edge for two links");
    assert_eq!(versions(&test, old).len(), 1);
}

#[test]
fn a_link_of_a_page_to_its_own_new_title_is_none() {
    let test = wiki();
    let thread = add(&test, 2, "Faden");
    save(&test, thread, 1, &[], "Siehe [[Schnur]].").unwrap();
    name(&test, thread, "Schnur", 10);
    assert!(backlinks(&test, thread).is_empty());
    assert!(edges(&test).is_empty());
}

#[test]
fn unlinked_mentions_look_for_the_new_title() {
    let test = wiki();
    let (thread, other) = (add(&test, 2, "Faden"), add(&test, 2, "Pendel"));
    save(&test, other, 1, &[], "Es hängt an einer Schnur.").unwrap();
    test.write(|tx| page_fts::rebuild(tx, DEVICE)).unwrap();
    let mentions = |test: &TestDb| {
        read_both!(test, |db| wiki_repo::unlinked_mentions(db, DEVICE, thread)
            .unwrap())
    };
    assert!(mentions(&test).is_empty());
    name(&test, thread, "Schnur", 10);
    assert_eq!(mentions(&test), [other]);
    trash(&test, other, true, 20);
    assert!(mentions(&test).is_empty());
}

#[test]
fn a_page_in_the_trash_is_in_no_list_and_comes_back_whole() {
    let test = wiki();
    let (thread, pendulum) = (add(&test, 2, "Faden"), add(&test, 2, "Pendel"));
    let (to_thread, text) = ("Am [[Faden]].", "Zum [[Pendel]] #mechanik");
    save(&test, pendulum, 1, &[], to_thread).unwrap();
    save(
        &test,
        thread,
        2,
        &[],
        &format!("---\nfach: Physik\n---\n{text}"),
    )
    .unwrap();
    test.write(|tx| page_fts::rebuild(tx, DEVICE)).unwrap();
    let seen = |test: &TestDb| {
        let wiki = Some(uuid(2));
        (
            titles(test),
            read_both!(test, |db| wiki_repo::pages_by_tag(db, wiki, "mechanik")
                .unwrap()),
            read_both!(test, |db| {
                wiki_repo::pages_by_property(db, wiki, "fach", "Physik").unwrap()
            }),
            read_both!(test, |db| wiki_repo::tags_in_use(db, wiki).unwrap()).len(),
            read_both!(test, |db| wiki_repo::properties_in_use(db, wiki).unwrap()).len(),
            backlinks(test, pendulum),
            edges(test).len(),
            found(test, "zum"),
        )
    };
    let before = seen(&test);
    assert_eq!(before.1, [thread]);
    assert_eq!(before.6, 2);

    trash(&test, thread, true, 50);
    let none: Vec<PageId> = Vec::new();
    let expected = (
        vec!["Pendel".to_owned()],
        none.clone(),
        none.clone(),
        0,
        0,
        none.clone(),
        0,
        none,
    );
    assert_eq!(seen(&test), expected);
    assert!(page(&test, thread).trashed, "still readable by its id");
    assert_eq!(
        find(&test, "Faden"),
        Some(thread),
        "the title stays its own"
    );
    let trashed = read_both!(test, |db| wiki_repo::trashed_pages(db, None).unwrap());
    assert_eq!(trashed.len(), 1);
    assert_eq!((trashed[0].page.id, trashed[0].at), (thread, at(50)));
    let elsewhere = read_both!(test, |db| {
        wiki_repo::trashed_pages(db, Some(uuid(9))).unwrap()
    });
    assert!(elsewhere.is_empty());

    trash(&test, thread, true, 60);
    let again = read_both!(test, |db| wiki_repo::trashed_pages(db, None).unwrap());
    assert_eq!(again[0].at, at(50), "it was there already");

    trash(&test, thread, false, 70);
    assert_eq!(seen(&test), before);
    assert!(read_both!(test, |db| wiki_repo::trashed_pages(db, None).unwrap()).is_empty());
}

#[test]
fn structural_links_of_a_page_in_the_trash_do_not_count() {
    let test = wiki();
    let (a, b) = (add(&test, 2, "A"), add(&test, 2, "B"));
    test.write(|tx| wiki_repo::add_page_link(tx, a, b)).unwrap();
    assert_eq!(edges(&test), [(a, b)]);
    trash(&test, b, true, 10);
    assert!(edges(&test).is_empty(), "to it");
    trash(&test, b, false, 20);
    trash(&test, a, true, 30);
    assert!(edges(&test).is_empty(), "from it");
    assert!(backlinks(&test, b).is_empty());
}

#[test]
fn the_claims_of_a_page_in_the_trash_rest_and_keep_their_state() {
    let (test, version) = seeded();
    let claim = add_structured_claim(&test, version, 1, 0.5);
    test.write(|tx| fts::rebuild(tx, DEVICE)).unwrap();
    let subject = pendulum(0.5).subject;
    let seen = |test: &TestDb| {
        (
            read_both!(test, |db| fts::search(db, DEVICE, "mass", 10).unwrap()).len(),
            read_both!(test, |db| fts::lookup_structured(db, &subject, None)
                .unwrap())
            .len(),
            read_both!(test, |db| wiki_repo::existing_claims(db, uuid(2)).unwrap()).len(),
            read_both!(test, |db| wiki_repo::compared_claims(db, uuid(2)).unwrap()).len(),
        )
    };
    let stored = |test: &TestDb| read_both!(test, |db| wiki_repo::claim(db, claim).unwrap());
    // Another page refers to it, and to a claim this device does not have.
    let note = add(&test, 2, "Notiz");
    let (known, missing) = (claim.to_string(), claim_id(999).to_string());
    let text = format!("Es ist schwer {{{{claim:{known}}}}} {{{{claim:{missing}}}}}.");
    save(&test, note, 1, &[], &text).unwrap();
    let claim_edges = |test: &TestDb| {
        let graph = read_both!(test, |db| wiki_repo::graph_edges(db, None).unwrap());
        graph.claim_edges.len()
    };
    assert_eq!(claim_edges(&test), 2);
    assert_eq!(seen(&test), (1, 1, 1, 1));
    let before = stored(&test);
    assert!(before.is_live());

    trash(&test, page_id(PAGE), true, 10);
    assert_eq!(seen(&test), (0, 0, 0, 0));
    assert_eq!(claim_edges(&test), 1, "only the one that is not here");
    let resting = stored(&test);
    assert!(resting.resting && !resting.is_live());
    assert_eq!(resting.status, before.status);
    let of_page = read_both!(test, |db| {
        wiki_repo::claims_of_page(db, page_id(PAGE)).unwrap()
    });
    assert_eq!(of_page.len(), 1, "what the page holds is still known");

    trash(&test, page_id(PAGE), false, 20);
    assert_eq!(seen(&test), (1, 1, 1, 1));
    assert_eq!(claim_edges(&test), 2);
    assert_eq!(stored(&test), before);
}

#[test]
fn a_claim_in_the_trash_makes_no_frame_linked() {
    let (test, version) = seeded();
    let draft = with_frame(draft(version, 1, Content::Structured(pendulum(0.5))));
    let proposal = integrated(version, draft, &[]);
    record(&test, 1, &proposal).unwrap();
    let inbound = |test: &TestDb| {
        read_both!(test, |db| wiki_repo::inbound_links(db, page_id(FRAME))
            .unwrap())
    };
    assert_eq!(inbound(&test), 1);
    trash(&test, page_id(PAGE), true, 10);
    assert_eq!(inbound(&test), 0);
}
