//! Finding pages and reading prose beside claims (T168, FR-105, FR-042, FR-088): `find_pages` by
//! tag, property, terms and expert, and `ask_with_prose` and `search_with_prose`, which keep the
//! claim hits of `ask` and `search` and list prose apart from them, never as an answer.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::{ClaimId, PageId};
use brain_kb::page_search::{
    ask_with_prose, find_pages, search_with_prose, FoundPage, PageFilter, PageMatch, ONLY_PROSE_GAP,
};
use brain_kb::pages::add_page;
use brain_kb::read::{ask, search, Query};
use brain_kb::view::ClaimView;
use brain_kb::KbError;
use brain_store::db::Transactions;
use brain_store::page_fts;
use brain_store::wiki_repo::{PageKind, StoredPage};
use brain_store::StoreError;
use common::*;

struct Wiki {
    test: TestDb,
    world: World,
    notizen: PageId,
    wagen: PageId,
}

/// Physik with the pages Pendel, Notizen and Doppelpendel, Mechanik with Wagen. Each page has a
/// head text; Pendel holds a claim, and the prose index is built.
fn wiki() -> Wiki {
    let (test, world) = (test_db(), World::new());
    let pendel = seed(&test);
    let add = |expert: &str, title: &str| {
        test.write(|tx| add_page(tx, &Actor::User, expert, title, PageKind::Concept))
            .unwrap()
            .id
    };
    let notizen = add("Physik", "Notizen");
    let doppelpendel = add("Physik", "Doppelpendel");
    let wagen = add("Mechanik", "Wagen");
    page_version(
        &test,
        pendel,
        1,
        None,
        "---\nstatus: entwurf\n---\nDas Pendel schwingt. #physik\n",
    );
    page_version(
        &test,
        notizen,
        2,
        None,
        "---\nstatus: fertig\n---\nMasse der Kugel am Pendel notieren. #physik\n",
    );
    page_version(
        &test,
        wagen,
        3,
        None,
        "Die Masse des Wagens wiegen. #mechanik\n",
    );
    page_version(&test, doppelpendel, 4, None, "Zwei Arme.\n");
    integrate(&test, &world, pendulum(pendel));
    index(&test);
    Wiki {
        test,
        world,
        notizen,
        wagen,
    }
}

fn index(test: &TestDb) {
    test.write(|tx| page_fts::rebuild(tx, DEVICE)).unwrap();
}

fn titles(pages: &[StoredPage]) -> Vec<&str> {
    pages.iter().map(|page| page.title.as_str()).collect()
}

fn found_titles(pages: &[FoundPage]) -> Vec<&str> {
    pages
        .iter()
        .map(|found| found.page.title.as_str())
        .collect()
}

fn matches(pages: &[FoundPage]) -> Vec<PageMatch> {
    pages.iter().map(|found| found.matched).collect()
}

fn ids(views: &[ClaimView]) -> Vec<ClaimId> {
    views.iter().map(|view| view.claim.id).collect()
}

fn find(wiki: &Wiki, filter: PageFilter<'_>) -> Vec<FoundPage> {
    wiki.test
        .read(|db| find_pages(db, &wiki.world.env(), &Actor::User, filter))
        .unwrap()
}

#[test]
fn find_pages_by_tag_and_property_lists_the_pages_whose_heads_match_by_title() {
    let wiki = wiki();
    let tag = |tag| PageFilter {
        tag: Some(tag),
        ..PageFilter::default()
    };
    assert_eq!(
        found_titles(&find(&wiki, tag("physik"))),
        ["Notizen", "Pendel"]
    );
    assert_eq!(
        matches(&find(&wiki, tag("physik"))),
        [PageMatch::Filter, PageMatch::Filter]
    );
    assert_eq!(
        found_titles(&find(&wiki, tag("#Physik"))),
        ["Notizen", "Pendel"]
    );
    assert_eq!(found_titles(&find(&wiki, tag("mechanik"))), ["Wagen"]);
    assert!(find(&wiki, tag("unbekannt")).is_empty());

    let property = |value| PageFilter {
        property: Some(("status", value)),
        ..PageFilter::default()
    };
    assert_eq!(found_titles(&find(&wiki, property("entwurf"))), ["Pendel"]);
    assert_eq!(found_titles(&find(&wiki, property("fertig"))), ["Notizen"]);
}

#[test]
fn find_pages_combines_filters_and_narrows_to_one_expert() {
    let wiki = wiki();
    let both = PageFilter {
        tag: Some("physik"),
        property: Some(("status", "fertig")),
        ..PageFilter::default()
    };
    assert_eq!(found_titles(&find(&wiki, both)), ["Notizen"]);

    let other_expert = PageFilter {
        tag: Some("physik"),
        expert: Some("Mechanik"),
        ..PageFilter::default()
    };
    assert!(find(&wiki, other_expert).is_empty());

    let expert_only = PageFilter {
        expert: Some("Physik"),
        ..PageFilter::default()
    };
    assert_eq!(
        found_titles(&find(&wiki, expert_only)),
        ["Doppelpendel", "Notizen", "Pendel"]
    );
}

#[test]
fn find_pages_by_terms_lists_title_matches_first_then_pages_whose_prose_matches() {
    let wiki = wiki();
    let terms = |terms| PageFilter {
        terms: Some(terms),
        ..PageFilter::default()
    };
    // "Doppelpendel" holds the word in its title only, "Pendel" in title and prose, "Notizen"
    // in its prose only.
    assert_eq!(
        found_titles(&find(&wiki, terms("pendel"))),
        ["Doppelpendel", "Pendel", "Notizen"]
    );
    assert_eq!(
        matches(&find(&wiki, terms("pendel"))),
        [PageMatch::Title, PageMatch::Title, PageMatch::OwnText],
        "a page found through its prose is marked as the owner's own text"
    );
    assert_eq!(
        found_titles(&find(&wiki, terms("Masse Kugel"))),
        ["Notizen"],
        "every word must match"
    );
    assert!(find(&wiki, terms("Quarks")).is_empty());
    assert!(
        find(&wiki, terms("  ?! ")).is_empty(),
        "text without a word finds nothing"
    );

    let narrowed = PageFilter {
        terms: Some("Masse"),
        tag: Some("mechanik"),
        ..PageFilter::default()
    };
    assert_eq!(found_titles(&find(&wiki, narrowed)), ["Wagen"]);
    let by_expert = PageFilter {
        terms: Some("Masse"),
        expert: Some("Physik"),
        ..PageFilter::default()
    };
    assert_eq!(found_titles(&find(&wiki, by_expert)), ["Notizen"]);
}

#[test]
fn find_pages_gives_the_same_pages_in_the_same_order_every_time() {
    let wiki = wiki();
    let filter = PageFilter {
        terms: Some("pendel"),
        ..PageFilter::default()
    };
    let first = find(&wiki, filter);
    assert_eq!(find(&wiki, filter), first);
}

#[test]
fn find_pages_refuses_a_search_without_a_filter_and_an_unknown_expert() {
    let wiki = wiki();
    let nothing = wiki
        .test
        .read(|db| find_pages(db, &wiki.world.env(), &Actor::User, PageFilter::default()));
    assert!(matches!(nothing, Err(KbError::Invalid(_))));

    let unknown = wiki.test.read(|db| {
        find_pages(
            db,
            &wiki.world.env(),
            &Actor::User,
            PageFilter {
                expert: Some("Quarkforschung"),
                ..PageFilter::default()
            },
        )
    });
    assert!(matches!(
        unknown,
        Err(KbError::Store(StoreError::NotFound { what: "expert", .. }))
    ));
}

#[test]
fn an_agent_may_find_pages_at_level_read_and_not_when_it_is_off() {
    let wiki = wiki();
    let filter = PageFilter {
        tag: Some("physik"),
        ..PageFilter::default()
    };
    let reader = Actor::agent("leser", AccessLevel::Read).unwrap();
    let found = wiki
        .test
        .read(|db| find_pages(db, &wiki.world.env(), &reader, filter))
        .unwrap();
    assert_eq!(found_titles(&found), ["Notizen", "Pendel"]);

    let off = Actor::agent("aus", AccessLevel::Off).unwrap();
    let refused = wiki
        .test
        .read(|db| find_pages(db, &wiki.world.env(), &off, filter));
    assert!(matches!(refused, Err(KbError::NotAllowed { .. })));
}

#[test]
fn ask_with_prose_keeps_the_claims_of_ask_and_lists_prose_apart_ranked_by_the_words_it_holds() {
    let wiki = wiki();
    let env = wiki.world.env();
    let question = "Welche Masse hat eine Kugel?";
    let plain = ask(&wiki.test, &env, &Actor::User, question, None).unwrap();
    let answer = ask_with_prose(&wiki.test, &env, &Actor::User, question, None).unwrap();

    assert_eq!(ids(&answer.claims), ids(&plain.claims));
    assert_eq!(answer.gaps, plain.gaps);
    // "Notizen" holds two words of the question, "Wagen" one.
    let prose: Vec<PageId> = answer.prose.iter().map(|page| page.id).collect();
    assert_eq!(prose, vec![wiki.notizen, wiki.wagen]);
}

#[test]
fn ask_with_prose_says_when_only_the_owners_own_text_matched() {
    let wiki = wiki();
    let env = wiki.world.env();
    let answer = ask_with_prose(&wiki.test, &env, &Actor::User, "Kugel", None).unwrap();

    assert!(answer.claims.is_empty(), "no answer part rests on prose");
    assert_eq!(titles(&answer.prose), ["Notizen"]);
    assert_eq!(
        answer.gaps,
        vec![
            "the wiki holds no claim for: Kugel".to_owned(),
            ONLY_PROSE_GAP.to_owned()
        ]
    );
    assert_eq!(ONLY_PROSE_GAP, "only the owner's own text matched");
}

#[test]
fn ask_with_prose_adds_no_gap_line_when_claims_matched_or_nothing_did() {
    let wiki = wiki();
    let env = wiki.world.env();
    let with_claim = ask_with_prose(&wiki.test, &env, &Actor::User, "Masse Pendel", None).unwrap();
    assert!(!with_claim.claims.is_empty());
    assert!(!with_claim.prose.is_empty());
    assert!(with_claim.gaps.is_empty());

    let nothing = ask_with_prose(&wiki.test, &env, &Actor::User, "Quarks", None).unwrap();
    assert!(nothing.prose.is_empty());
    assert_eq!(
        nothing.gaps,
        vec!["the wiki holds no claim for: Quarks".to_owned()]
    );
}

#[test]
fn ask_with_prose_counts_a_word_once_in_any_case_and_with_punctuation() {
    let wiki = wiki();
    let env = wiki.world.env();
    let answer = ask_with_prose(
        &wiki.test,
        &env,
        &Actor::User,
        "Pendel? pendel Masse Wagens",
        None,
    )
    .unwrap();
    // "Notizen" and "Wagen" hold two words of the question, "Pendel" one, however often it is
    // asked.
    let prose = titles(&answer.prose);
    assert_eq!(prose.len(), 3, "{prose:?}");
    assert_eq!(prose[2], "Pendel", "{prose:?}");
}

#[test]
fn ask_with_prose_ranks_pages_holding_as_many_words_as_the_prose_index_does() {
    let wiki = wiki();
    // A short page about nothing but the word, which bm25 ranks first.
    let waage = wiki
        .test
        .write(|tx| add_page(tx, &Actor::User, "Mechanik", "Waage", PageKind::Concept))
        .unwrap()
        .id;
    page_version(&wiki.test, waage, 5, None, "Masse, Masse, Masse.\n");
    index(&wiki.test);
    let env = wiki.world.env();
    let answer = ask_with_prose(&wiki.test, &env, &Actor::User, "Masse", None).unwrap();
    let indexed: Vec<PageId> = wiki
        .test
        .read(|db| page_fts::search(db, DEVICE, "Masse", 10))
        .unwrap()
        .into_iter()
        .map(|hit| hit.page_id)
        .collect();
    let prose: Vec<PageId> = answer.prose.iter().map(|page| page.id).collect();
    assert_eq!(prose.len(), 3);
    assert_eq!(indexed[0], waage);
    assert_eq!(prose, indexed);
}

#[test]
fn ask_with_prose_keeps_to_the_named_expert_and_refuses_an_unknown_one() {
    let wiki = wiki();
    let env = wiki.world.env();
    let answer = ask_with_prose(&wiki.test, &env, &Actor::User, "Masse", Some("Mechanik")).unwrap();
    assert_eq!(titles(&answer.prose), ["Wagen"]);
    assert!(answer.claims.is_empty());
    assert!(answer.gaps.contains(&ONLY_PROSE_GAP.to_owned()));

    let unknown = ask_with_prose(&wiki.test, &env, &Actor::User, "Masse", Some("Quarks"));
    assert!(matches!(
        unknown,
        Err(KbError::Store(StoreError::NotFound { what: "expert", .. }))
    ));
}

#[test]
fn an_agent_off_may_not_ask_with_prose_and_one_at_read_may() {
    let wiki = wiki();
    let env = wiki.world.env();
    let off = Actor::agent("aus", AccessLevel::Off).unwrap();
    assert!(matches!(
        ask_with_prose(&wiki.test, &env, &off, "Masse", None),
        Err(KbError::NotAllowed { .. })
    ));
    let reader = Actor::agent("leser", AccessLevel::Read).unwrap();
    let answer = ask_with_prose(&wiki.test, &env, &reader, "Masse", None).unwrap();
    assert!(!answer.prose.is_empty());
}

#[test]
fn search_with_prose_keeps_the_claims_of_search_and_lists_prose_in_index_order() {
    let wiki = wiki();
    let env = wiki.world.env();
    let query = Query::Terms("Masse".into());
    let plain = wiki
        .test
        .read(|db| search(db, &env, &Actor::User, &query, None))
        .unwrap();
    let found = wiki
        .test
        .read(|db| search_with_prose(db, &env, &Actor::User, &query, None))
        .unwrap();
    assert_eq!(ids(&found.claims), ids(&plain));
    assert!(found.gaps.is_empty());

    let index_order: Vec<PageId> = wiki
        .test
        .read(|db| page_fts::search(db, DEVICE, "Masse", 100))
        .unwrap()
        .into_iter()
        .map(|hit| hit.page_id)
        .collect();
    let prose: Vec<PageId> = found.prose.iter().map(|page| page.id).collect();
    assert_eq!(prose, index_order);
    assert_eq!(prose.len(), 2);
}

#[test]
fn search_with_prose_says_when_only_prose_matched_and_gives_no_prose_for_a_structured_query() {
    let wiki = wiki();
    let env = wiki.world.env();
    let only_prose = wiki
        .test
        .read(|db| search_with_prose(db, &env, &Actor::User, &Query::Terms("Kugel".into()), None))
        .unwrap();
    assert!(only_prose.claims.is_empty());
    assert_eq!(titles(&only_prose.prose), ["Notizen"]);
    assert_eq!(only_prose.gaps, vec![ONLY_PROSE_GAP.to_owned()]);

    let structured = Query::Structured {
        subject: brain_core::claim::Atom::Surface("Kugel".into()),
        property: None,
        scope: Vec::new(),
    };
    let found = wiki
        .test
        .read(|db| search_with_prose(db, &env, &Actor::User, &structured, None))
        .unwrap();
    assert!(found.claims.is_empty());
    assert!(found.prose.is_empty());
    assert!(found.gaps.is_empty());
}
