//! The tags and properties of the pages (T150, FR-105): the filters by one of them and the lists of
//! those in use, over the heads only, with every head counting while a page is in conflict.

mod common;

use brain_store::db::Transactions;
use brain_store::wiki_repo;
use common::fixtures::uuid;
use common::page_versions::{add, add_wiki, save, wiki};
use common::{read_both, TestDb};
use uuid::Uuid;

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
    let mut everywhere = vec![b, e];
    everywhere.sort();
    assert_eq!(by_tag("physik", None), everywhere, "every wiki");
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

/// The tags in use with their number of pages.
fn tags(test: &TestDb, wiki: Option<Uuid>) -> Vec<(String, u32)> {
    read_both!(test, |db| wiki_repo::tags_in_use(db, wiki).unwrap())
        .into_iter()
        .map(|used| (used.tag, used.pages))
        .collect()
}

/// The properties in use as `key=value` with their number of pages.
fn properties(test: &TestDb, wiki: Option<Uuid>) -> Vec<(String, u32)> {
    read_both!(test, |db| wiki_repo::properties_in_use(db, wiki).unwrap())
        .into_iter()
        .map(|used| (format!("{}={}", used.key, used.value), used.pages))
        .collect()
}

fn counted(expected: &[(&str, u32)]) -> Vec<(String, u32)> {
    expected
        .iter()
        .map(|(label, pages)| ((*label).to_owned(), *pages))
        .collect()
}

#[test]
fn the_tags_and_properties_in_use_come_with_the_number_of_pages_whose_heads_carry_them() {
    let test = wiki();
    add_wiki(&test, 3, 4, "Chemie");
    let (a, b, c) = (add(&test, 2, "A"), add(&test, 2, "B"), add(&test, 4, "C"));
    assert!(tags(&test, None).is_empty());
    assert!(properties(&test, None).is_empty());
    save(
        &test,
        a,
        1,
        &[],
        "---\nstatus: entwurf\nautoren: [Ben, Anna, Ben]\noffen:\n---\n#Physik und #physik.",
    )
    .unwrap();
    save(&test, b, 2, &[], "---\nstatus: alt\n---\n#alt.").unwrap();
    save(&test, b, 3, &[2], "---\nstatus: entwurf\n---\n#physik.").unwrap();
    save(
        &test,
        c,
        4,
        &[],
        "---\nstatus: Entwurf\n---\n#physik #chemie.",
    )
    .unwrap();

    assert_eq!(
        tags(&test, Some(uuid(2))),
        counted(&[("physik", 2)]),
        "neither another wiki nor an earlier version counts"
    );
    assert_eq!(
        tags(&test, None),
        counted(&[("chemie", 1), ("physik", 3)]),
        "every wiki, by tag"
    );
    assert_eq!(
        properties(&test, Some(uuid(2))),
        counted(&[
            ("autoren=Anna", 1),
            ("autoren=Ben", 1),
            ("offen=", 1),
            ("status=entwurf", 2),
        ]),
        "a value written twice in a list counts its page once"
    );
    assert_eq!(
        properties(&test, Some(uuid(4))),
        counted(&[("status=Entwurf", 1)]),
        "values are told apart as written"
    );
}

#[test]
fn a_page_in_conflict_counts_once_for_a_tag_of_both_heads() {
    let test = wiki();
    let page = add(&test, 2, "Seite");
    save(&test, page, 1, &[], "Ausgang.").unwrap();
    save(&test, page, 2, &[1], "---\nstatus: a\n---\n#beide #links.").unwrap();
    save(&test, page, 3, &[1], "---\nstatus: a\n---\n#beide #rechts.").unwrap();

    assert_eq!(
        tags(&test, None),
        counted(&[("beide", 1), ("links", 1), ("rechts", 1)])
    );
    assert_eq!(properties(&test, None), counted(&[("status=a", 1)]));

    save(&test, page, 4, &[2, 3], "Zusammengeführt #beide.").unwrap();

    assert_eq!(tags(&test, None), counted(&[("beide", 1)]));
    assert!(properties(&test, None).is_empty());
}
