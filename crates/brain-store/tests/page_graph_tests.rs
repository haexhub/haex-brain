//! What the page versions say about a wiki (T150, FR-105, FR-107, SC-042): backlinks, unlinked
//! mentions and the edges of the graph, over the heads only, with every
//! head counting while a page is in conflict.

mod common;

use brain_core::ids::{ClaimId, PageId};
use brain_store::db::Transactions;
use brain_store::page_fts;
use brain_store::wiki_repo::{self, Backlink, ClaimEdge, PageEdge, StoredLink};
use common::fixtures::*;
use common::page_versions::{add, add_wiki, save, version_id, wiki};
use common::{read_both, TestDb, DEVICE};

const CLAIM: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e5f";
const OTHER_CLAIM: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e60";

fn backlinks(test: &TestDb, page: PageId) -> Vec<Backlink> {
    read_both!(test, |db| wiki_repo::backlinks(db, page).unwrap())
}

fn from_pages(test: &TestDb, page: PageId) -> Vec<PageId> {
    backlinks(test, page).iter().map(|b| b.page_id).collect()
}

fn sorted(mut pages: Vec<PageId>) -> Vec<PageId> {
    pages.sort();
    pages
}

// ---- backlinks ----

#[test]
fn backlinks_are_the_structural_links_and_the_links_of_the_heads_of_other_pages() {
    let test = wiki();
    let (target, a, b, c) = (
        add(&test, 2, "Pendel"),
        add(&test, 2, "A"),
        add(&test, 2, "B"),
        add(&test, 2, "C"),
    );
    test.write(|tx| wiki_repo::add_page_link(tx, a, target))
        .unwrap();
    test.write(|tx| wiki_repo::add_page_link(tx, b, target))
        .unwrap();
    save(
        &test,
        b,
        1,
        &[],
        "Siehe [[Pendel]] und ![[Pendel#Periode]].",
    )
    .unwrap();
    save(&test, c, 2, &[], "Siehe ![[Pendel]].").unwrap();
    save(&test, target, 3, &[], "Ich verweise auf [[Pendel]] selbst.").unwrap();

    let found = backlinks(&test, target);

    let mut expected = vec![
        Backlink {
            page_id: a,
            structural: true,
            prose: false,
        },
        Backlink {
            page_id: b,
            structural: true,
            prose: true,
        },
        Backlink {
            page_id: c,
            structural: false,
            prose: true,
        },
    ];
    expected.sort_by_key(|link| link.page_id);
    assert_eq!(found, expected, "a page does not link to itself");
}

#[test]
fn a_link_removed_in_a_later_version_is_gone_now_and_still_in_the_earlier_version() {
    let test = wiki();
    let (target, other) = (add(&test, 2, "Pendel"), add(&test, 2, "Quelle"));
    save(
        &test,
        other,
        1,
        &[],
        "Mehr bei [[Pendel#Periode|der Periode]].",
    )
    .unwrap();
    assert_eq!(from_pages(&test, target), vec![other]);

    save(&test, other, 2, &[1], "Nichts mehr davon.").unwrap();

    assert!(from_pages(&test, target).is_empty());
    let earlier = test
        .read(|db| wiki_repo::links_of_version(db, version_id(1)))
        .unwrap();
    assert_eq!(
        earlier,
        vec![StoredLink {
            to_page: target,
            heading: Some("Periode".into()),
            alias: Some("der Periode".into()),
            embed: false,
        }]
    );
    assert!(test
        .read(|db| wiki_repo::links_of_version(db, version_id(2)))
        .unwrap()
        .is_empty());
}

#[test]
fn during_a_conflict_the_links_of_every_head_count_and_after_the_merge_the_merge_alone() {
    let test = wiki();
    let (left, right, only_merged) = (
        add(&test, 2, "Links"),
        add(&test, 2, "Rechts"),
        add(&test, 2, "Gemeinsam"),
    );
    let page = add(&test, 2, "Seite");
    save(&test, page, 1, &[], "Ausgang.").unwrap();
    save(&test, page, 2, &[1], "Zweig mit [[Links]].").unwrap();
    save(&test, page, 3, &[1], "Zweig mit [[Rechts]].").unwrap();

    assert_eq!(from_pages(&test, left), vec![page]);
    assert_eq!(from_pages(&test, right), vec![page]);

    save(
        &test,
        page,
        4,
        &[2, 3],
        "Zusammengeführt mit [[Gemeinsam]].",
    )
    .unwrap();

    assert!(from_pages(&test, left).is_empty());
    assert!(from_pages(&test, right).is_empty());
    assert_eq!(from_pages(&test, only_merged), vec![page]);
}

#[test]
fn a_page_reached_only_from_prose_has_an_inbound_link() {
    let test = wiki();
    let (target, source) = (add(&test, 2, "Pendel"), add(&test, 2, "Quelle"));
    let count =
        |test: &TestDb| read_both!(test, |db| wiki_repo::inbound_links(db, target).unwrap());
    assert_eq!(count(&test), 0);

    save(&test, source, 1, &[], "Siehe [[Pendel]].").unwrap();
    assert_eq!(count(&test), 1);

    test.write(|tx| wiki_repo::add_page_link(tx, source, target))
        .unwrap();
    assert_eq!(count(&test), 1, "one page counts once, however it links");
}

// ---- unlinked mentions ----

#[test]
fn unlinked_mentions_are_head_texts_that_name_the_title_without_a_link() {
    let test = wiki();
    add_wiki(&test, 3, 4, "Chemie");
    let target = add(&test, 2, "Pendel");
    let (mentions, linked, structural, other_word, elsewhere) = (
        add(&test, 2, "Erwähnt"),
        add(&test, 2, "Verlinkt"),
        add(&test, 2, "Strukturell"),
        add(&test, 2, "Anderes Wort"),
        add(&test, 4, "Fremd"),
    );
    save(&test, mentions, 1, &[], "Das pendel schwingt.").unwrap();
    save(
        &test,
        linked,
        2,
        &[],
        "Das Pendel, siehe [[Pendel]], schwingt.",
    )
    .unwrap();
    save(&test, structural, 3, &[], "Ein Pendel.").unwrap();
    test.write(|tx| wiki_repo::add_page_link(tx, structural, target))
        .unwrap();
    save(&test, other_word, 4, &[], "Ein Doppelpendel.").unwrap();
    save(&test, elsewhere, 5, &[], "Ein Pendel in der Chemie.").unwrap();
    save(&test, target, 6, &[], "Das Pendel über das Pendel.").unwrap();
    test.write(|tx| page_fts::rebuild(tx, DEVICE)).unwrap();

    let found = read_both!(test, |db| wiki_repo::unlinked_mentions(db, DEVICE, target)
        .unwrap());

    assert_eq!(found, vec![mentions]);
}

#[test]
fn an_earlier_version_that_named_the_title_is_no_mention() {
    let test = wiki();
    let (target, page) = (add(&test, 2, "Pendel"), add(&test, 2, "Seite"));
    save(&test, page, 1, &[], "Ein Pendel.").unwrap();
    save(&test, page, 2, &[1], "Nichts.").unwrap();
    test.write(|tx| page_fts::rebuild(tx, DEVICE)).unwrap();

    let found = test
        .read(|db| wiki_repo::unlinked_mentions(db, DEVICE, target))
        .unwrap();

    assert!(found.is_empty());
}

// ---- graph edges ----

#[test]
fn the_graph_joins_pages_by_both_link_tables_and_pages_to_claims_by_references() {
    let test = wiki();
    add_wiki(&test, 3, 4, "Chemie");
    let (a, b, c, outside) = (
        add(&test, 2, "A"),
        add(&test, 2, "B"),
        add(&test, 2, "C"),
        add(&test, 4, "Fremd"),
    );
    test.write(|tx| wiki_repo::add_page_link(tx, a, b)).unwrap();
    save(
        &test,
        a,
        1,
        &[],
        &format!("[[B]] [[C]] [[A]] [[Fehlt]] {{{{claim:{CLAIM}}}}} ![[claim:{CLAIM}]]"),
    )
    .unwrap();
    save(
        &test,
        outside,
        2,
        &[],
        &format!("[[Fremd]] und {{{{claim:{OTHER_CLAIM}}}}}."),
    )
    .unwrap();

    let graph = read_both!(test, |db| wiki_repo::graph_edges(db, Some(uuid(2)))
        .unwrap());

    let mut expected = vec![
        PageEdge {
            from: a,
            to: b,
            structural: true,
            prose: true,
        },
        PageEdge {
            from: a,
            to: c,
            structural: false,
            prose: true,
        },
    ];
    expected.sort_by_key(|edge| (edge.from, edge.to));
    assert_eq!(
        graph.page_edges, expected,
        "one edge per pair, none to a page that does not exist, none to itself, in id order"
    );
    let claim = ClaimId::from_uuid(CLAIM.parse().unwrap());
    assert_eq!(
        graph.claim_edges,
        vec![
            ClaimEdge {
                from: a,
                claim,
                embed: false
            },
            ClaimEdge {
                from: a,
                claim,
                embed: true
            },
        ]
    );
    let everything = test.read(|db| wiki_repo::graph_edges(db, None)).unwrap();
    assert_eq!(
        everything.claim_edges.len(),
        3,
        "the other wiki's reference too"
    );
}

#[test]
fn the_graph_follows_the_heads_of_a_conflict_and_then_the_merge() {
    let test = wiki();
    let (b, c) = (add(&test, 2, "B"), add(&test, 2, "C"));
    let a = add(&test, 2, "A");
    save(&test, a, 1, &[], "Ausgang.").unwrap();
    save(&test, a, 2, &[1], "[[B]]").unwrap();
    save(&test, a, 3, &[1], "[[C]]").unwrap();
    let targets = |test: &TestDb| -> Vec<PageId> {
        let graph = test.read(|db| wiki_repo::graph_edges(db, None)).unwrap();
        graph.page_edges.iter().map(|edge| edge.to).collect()
    };
    assert_eq!(sorted(targets(&test)), sorted(vec![b, c]));

    save(&test, a, 4, &[2, 3], "[[C]]").unwrap();

    assert_eq!(targets(&test), vec![c]);
}
