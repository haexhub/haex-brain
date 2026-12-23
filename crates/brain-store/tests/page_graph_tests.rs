//! What the page versions say about a wiki (T150, FR-105, FR-107, SC-042): backlinks, unlinked
//! mentions, the tag and property filters and the edges of the graph, over the heads only, with
//! every head counting while a page is in conflict.

mod common;

use brain_core::ids::{ClaimId, PageId};
use brain_store::db::Transactions;
use brain_store::page_fts;
use brain_store::wiki_repo::{
    self, Backlink, ClaimEdge, NewExpert, NewPage, PageEdge, PageKind, StoredLink,
};
use common::fixtures::*;
use common::page_versions::{save, version_id};
use common::{read_both, test_db, TestDb, DEVICE};
use uuid::Uuid;

const CLAIM: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e5f";
const OTHER_CLAIM: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e60";

/// An expert with its wiki (id 2) and no page.
fn wiki() -> TestDb {
    let test = test_db();
    add_wiki(&test, 1, 2, "Physik");
    test
}

fn add_wiki(test: &TestDb, expert: u128, wiki: u128, name: &str) {
    test.write(|tx| {
        wiki_repo::create_expert_with_wiki(
            tx,
            &NewExpert {
                expert_id: uuid(expert),
                wiki_id: uuid(wiki),
                name,
                domain_description: "x",
            },
        )
    })
    .unwrap();
}

/// A page whose id derives from its title, as `[[Title]]` links resolve it.
fn add(test: &TestDb, wiki: u128, title: &str) -> PageId {
    let id = PageId::derive(uuid(wiki), title);
    test.write(|tx| {
        wiki_repo::add_page(
            tx,
            &NewPage {
                id,
                wiki_id: uuid(wiki),
                title,
                kind: PageKind::Concept,
            },
        )
    })
    .unwrap();
    id
}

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

// ---- tags and properties ----

#[test]
fn the_tag_and_property_filters_list_exactly_the_pages_whose_heads_match() {
    let test = wiki();
    add_wiki(&test, 3, 4, "Chemie");
    let (a, b, c, d, e) = (
        add(&test, 2, "A"),
        add(&test, 2, "B"),
        add(&test, 2, "C"),
        add(&test, 2, "D"),
        add(&test, 4, "E"),
    );
    save(
        &test,
        a,
        1,
        &[],
        "---\nstatus: entwurf\nautoren: [Anna, Ben]\n---\nText #Physik/Mechanik.",
    )
    .unwrap();
    save(&test, b, 2, &[], "---\nstatus: fertig\n---\nText #physik.").unwrap();
    save(&test, c, 3, &[], "Alt #physik.").unwrap();
    save(&test, c, 4, &[3], "Neu ohne Tag.").unwrap();
    save(&test, d, 5, &[], "Nur #chemie.").unwrap();
    save(&test, e, 6, &[], "Fremde Seite #physik.\n").unwrap();
    let wiki_id = Some(uuid(2));

    let by_tag = |tag: &str, wiki: Option<Uuid>| {
        read_both!(test, |db| wiki_repo::pages_by_tag(db, wiki, tag).unwrap())
    };
    let by_property = |key: &str, value: &str, wiki: Option<Uuid>| {
        read_both!(test, |db| wiki_repo::pages_by_property(
            db, wiki, key, value
        )
        .unwrap())
    };

    assert_eq!(
        by_tag("physik", wiki_id),
        vec![b],
        "c's tag is in an earlier version only"
    );
    assert_eq!(
        by_tag("#Physik", wiki_id),
        vec![b],
        "case and a leading # do not matter"
    );
    assert_eq!(by_tag("physik/mechanik", wiki_id), vec![a]);
    assert_eq!(by_tag("physik", None), sorted(vec![b, e]), "every wiki");
    assert!(by_tag("unbekannt", None).is_empty());
    assert_eq!(by_property("status", "entwurf", wiki_id), vec![a]);
    assert_eq!(by_property("status", "fertig", None), vec![b]);
    assert_eq!(
        by_property("autoren", "Ben", None),
        vec![a],
        "one value of a list counts"
    );
    assert!(
        by_property("status", "Entwurf", None).is_empty(),
        "values are compared as written"
    );
}

#[test]
fn the_filters_count_every_head_of_a_conflict() {
    let test = wiki();
    let page = add(&test, 2, "Seite");
    save(&test, page, 1, &[], "Ausgang.").unwrap();
    save(&test, page, 2, &[1], "---\nstatus: a\n---\nEins #links.").unwrap();
    save(&test, page, 3, &[1], "---\nstatus: b\n---\nZwei #rechts.").unwrap();

    let found = |tag: &str| {
        test.read(|db| wiki_repo::pages_by_tag(db, None, tag))
            .unwrap()
    };
    let status = |value: &str| {
        test.read(|db| wiki_repo::pages_by_property(db, None, "status", value))
            .unwrap()
    };
    assert_eq!(found("links"), vec![page]);
    assert_eq!(found("rechts"), vec![page]);
    assert_eq!(status("a"), vec![page]);
    assert_eq!(status("b"), vec![page]);

    save(&test, page, 4, &[2, 3], "Zusammengeführt #links.").unwrap();

    assert_eq!(found("links"), vec![page]);
    assert!(found("rechts").is_empty());
    assert!(status("a").is_empty());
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
