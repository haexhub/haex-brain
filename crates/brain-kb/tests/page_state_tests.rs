//! Renaming a page and the trash through the facade (T184, FR-115, FR-116): who may, what is
//! refused, and that nothing of a page in the trash is used for an answer.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::claim::ClaimStatus;
use brain_core::conflict::Decision;
use brain_core::ids::{ClaimId, PageId};
use brain_kb::decide::decide;
use brain_kb::json::{claim_json, page_json};
use brain_kb::page_search::{find_pages, search_with_prose, PageFilter};
use brain_kb::page_state::{rename_page, restore_page, trash_page, trashed_pages};
use brain_kb::page_text::{
    open_page, open_page_by_title, page_history, save_page_text, Mark, ReferenceState,
};
use brain_kb::pages::{add_page, find_page, page_view};
use brain_kb::propose::{propose, propose_with, FetchedProposal, ModelShare};
use brain_kb::read::{ask, disagreements, viewpoints, where_from, Query};
use brain_kb::{KbError, KbResult};
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, PageKind, StoredPage};
use brain_store::StoreError;
use common::page_wiki::{agent, assistant, wiki};
use common::{integrate, pendulum, seed, test_db, weighed, TestDb, World};

fn rename(test: &TestDb, world: &World, page: PageId, title: &str) -> KbResult<StoredPage> {
    test.write(|tx| rename_page(tx, &world.env(), &Actor::User, page, title))
}

fn trash(test: &TestDb, world: &World, page: PageId) {
    let moved = trash_page(test, &world.env(), &Actor::User, page).unwrap();
    assert!(moved.page.trashed && moved.upkeep_failed.is_none());
}

fn restore(test: &TestDb, world: &World, page: PageId) {
    let moved = restore_page(test, &world.env(), &Actor::User, page).unwrap();
    assert!(!moved.page.trashed && moved.upkeep_failed.is_none());
}

fn add(test: &TestDb, title: &str) -> KbResult<StoredPage> {
    test.write(|tx| add_page(tx, &Actor::User, "Physik", title, PageKind::Concept))
}

fn refusal<T: std::fmt::Debug>(result: KbResult<T>) -> String {
    match result.unwrap_err() {
        KbError::Invalid(reason) => reason,
        other => panic!("another error: {other:?}"),
    }
}

fn asked(test: &TestDb, world: &World) -> Vec<ClaimId> {
    let answer = ask(test, &world.env(), &Actor::User, "Pendel", None).unwrap();
    answer.claims.iter().map(|view| view.claim.id).collect()
}

#[test]
fn only_the_user_renames_trashes_restores_and_sees_the_trash() {
    let wiki = wiki();
    let env = wiki.world.env();
    for actor in [assistant(), agent(AccessLevel::ReadPropose)] {
        let refused = |result: KbResult<StoredPage>| {
            assert!(
                matches!(result, Err(KbError::NotAllowed { .. })),
                "{result:?}"
            );
        };
        let test = &wiki.test;
        refused(test.write(|tx| rename_page(tx, &env, &actor, wiki.target, "Neu")));
        refused(trash_page(test, &env, &actor, wiki.target).map(|moved| moved.page));
        refused(restore_page(test, &env, &actor, wiki.target).map(|moved| moved.page));
        let listed = test.read(|db| trashed_pages(db, &actor));
        assert!(matches!(listed, Err(KbError::NotAllowed { .. })));
    }
}

#[test]
fn a_title_another_page_has_or_had_is_refused_with_the_reason() {
    let wiki = wiki();
    let (test, world) = (&wiki.test, &wiki.world);
    let renamed = rename(test, world, wiki.target, "  Oszillation ").unwrap();
    assert_eq!(renamed.title, "Oszillation");
    assert_eq!(
        rename(test, world, wiki.target, "Oszillation").unwrap(),
        renamed
    );

    let has = refusal(rename(test, world, wiki.page, "Oszillation"));
    assert!(has.contains("already has a page"), "{has}");
    for reason in [
        refusal(rename(test, world, wiki.page, "Schwingung")),
        refusal(add(test, "Schwingung")),
    ] {
        assert!(reason.contains("earlier one"), "{reason}");
        assert!(reason.contains("Oszillation"), "{reason}");
    }
    assert!(refusal(rename(test, world, wiki.page, "  ")).contains("needs a title"));

    trash(test, world, wiki.target);
    for reason in [
        refusal(rename(test, world, wiki.page, "Oszillation")),
        refusal(add(test, "Oszillation")),
        refusal(rename(test, world, wiki.target, "Neu")),
    ] {
        assert!(reason.contains("in the trash"), "{reason}");
    }
}

#[test]
fn a_page_in_the_trash_is_opened_by_its_titles_only_for_the_user() {
    let wiki = wiki();
    let (test, world) = (&wiki.test, &wiki.world);
    rename(test, world, wiki.target, "Oszillation").unwrap();
    trash(test, world, wiki.target);
    for title in ["Schwingung", "Oszillation"] {
        let opened = |actor: &Actor| {
            test.read(|db| open_page_by_title(db, &world.env(), actor, "Physik", title))
        };
        let page = opened(&Actor::User).unwrap().page;
        assert!(page.id == wiki.target && page.trashed, "{title}");
        let hidden = opened(&assistant());
        assert!(
            matches!(
                hidden,
                Err(KbError::Store(StoreError::NotFound { what: "page", .. }))
            ),
            "{title}"
        );
    }
}

#[test]
fn a_link_with_the_earlier_title_opens_the_renamed_page() {
    let wiki = wiki();
    wiki.save(&wiki.first_text(), None);
    rename(&wiki.test, &wiki.world, wiki.target, "Oszillation").unwrap();
    let link = &wiki.open(wiki.page).heads[0].links[0];
    assert_eq!(link.target, "Schwingung", "the text stays as it is");
    assert_eq!(link.page.as_ref().unwrap().title, "Oszillation");
    assert_eq!(wiki.open(wiki.target).backlinks[0].page.id, wiki.page);
    let filter = PageFilter {
        terms: Some("oszillation"),
        ..PageFilter::default()
    };
    let found = wiki
        .test
        .read(|db| find_pages(db, &wiki.world.env(), &Actor::User, filter))
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].page.id, wiki.target);
}

#[test]
fn nothing_of_a_page_in_the_trash_answers_and_restoring_brings_it_back() {
    let wiki = wiki();
    let (test, world) = (&wiki.test, &wiki.world);
    let env = world.env();
    let first = wiki.save(&wiki.first_text(), None);
    let searched = || {
        let query = Query::Terms("vermutung".into());
        let found = test.read(|db| search_with_prose(db, &env, &Actor::User, &query, None));
        found.unwrap().prose.len()
    };
    let before = asked(test, world);
    assert!(before.contains(&wiki.pendulum));
    assert_eq!(searched(), 1);

    trash(test, world, wiki.page);
    assert!(asked(test, world).is_empty());
    assert_eq!(searched(), 0);
    let listed = test.read(|db| trashed_pages(db, &Actor::User)).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].page.id, wiki.page);
    let saved = save_page_text(
        test,
        &env,
        &Actor::User,
        wiki.page,
        "Neu",
        "edit",
        Some(first),
    );
    assert!(refusal(saved).contains("in the trash"));
    let proposed = propose(test, &env, &Actor::User, pendulum(wiki.page));
    assert!(refusal(proposed).contains("in the trash"));

    restore(test, world, wiki.page);
    assert_eq!(asked(test, world), before);
    assert_eq!(searched(), 1);
    assert_eq!(wiki.open(wiki.page).heads[0].version.id, first);
}

#[test]
fn a_page_in_the_trash_is_open_to_the_user_only() {
    let wiki = wiki();
    wiki.save(&wiki.first_text(), None);
    trash(&wiki.test, &wiki.world, wiki.page);
    let env = wiki.world.env();
    let proposer = agent(AccessLevel::ReadPropose);
    let opened = wiki.open(wiki.page);
    assert_eq!(page_json(&opened.page)["trashed"], true);
    for actor in [assistant(), agent(AccessLevel::Read)] {
        let gone = |result: KbResult<()>| {
            let missing = matches!(result, Err(KbError::Store(StoreError::NotFound { .. })));
            assert!(missing, "{result:?}");
        };
        let test = &wiki.test;
        gone(test.read(|db| open_page(db, &env, &actor, wiki.page).map(drop)));
        gone(test.read(|db| page_view(db, &actor, wiki.page).map(drop)));
        gone(test.read(|db| page_history(db, &actor, wiki.page).map(drop)));
        gone(test.read(|db| find_page(db, &actor, "Physik", "Pendel").map(drop)));
        gone(propose(test, &env, &proposer, pendulum(wiki.page)).map(drop));
        gone(test.read(|db| where_from(db, &env, &actor, wiki.pendulum).map(drop)));
    }
}

#[test]
fn a_reference_to_a_resting_claim_says_so_and_verifies_nothing() {
    let wiki = wiki();
    let (test, world) = (&wiki.test, &wiki.world);
    let text = format!("Das Pendel wiegt 0,50 kg {{{{claim:{}}}}}.", wiki.pendulum);
    save_page_text(
        test,
        &world.env(),
        &Actor::User,
        wiki.target,
        &text,
        "edit",
        None,
    )
    .unwrap();
    let mark = || wiki.open(wiki.target).heads[0].statements[0].mark;
    assert_eq!(mark(), Mark::Verified);
    trash(test, world, wiki.page);
    assert_eq!(mark(), Mark::OwnNote);
    let opened = wiki.open(wiki.target);
    let ReferenceState::Present(view) = &opened.heads[0].references[0].state else {
        panic!("the claim is still there");
    };
    let card = claim_json(view);
    let env = world.env();
    let for_agent = test
        .read(|db| open_page(db, &env, &agent(AccessLevel::Read), wiki.target))
        .unwrap();
    let state = &for_agent.heads[0].references[0].state;
    assert!(matches!(state, ReferenceState::Resting), "{state:?}");
    assert_eq!(card["resting"], true);
    assert_eq!(card["page"]["title"], "Pendel");
    restore(test, world, wiki.page);
    assert_eq!(mark(), Mark::Verified);
}

#[test]
fn a_resting_claim_disputes_no_other_and_the_disagreement_comes_back_with_it() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let other = add(&test, "Gewicht").unwrap().id;
    let half = integrate(&test, &world, pendulum(page));
    let seven = weighed(&world, other, "notes/sieben.txt", "7,00", 7.0);
    let seven = integrate(&test, &world, seven);
    let env = world.env();
    let open = || {
        let listed = test.read(|db| disagreements(db, &env, &Actor::User, None));
        listed.unwrap().len()
    };
    let status = |claim| test.read(|db| wiki_repo::claim(db, claim)).unwrap().status;
    assert_eq!((open(), status(half)), (1, ClaimStatus::Disagreeing));

    trash(&test, &world, other);
    assert_eq!((open(), status(half)), (0, ClaimStatus::Integrated));
    assert_eq!(asked(&test, &world), [half]);
    assert_eq!(status(seven), ClaimStatus::Disagreeing, "its state is kept");

    restore(&test, &world, other);
    assert_eq!((open(), status(half)), (1, ClaimStatus::Disagreeing));
    assert_eq!(asked(&test, &world).len(), 2);
}

#[test]
fn a_link_to_a_page_in_the_trash_names_it_to_the_user_only() {
    let wiki = wiki();
    wiki.save(&wiki.first_text(), None);
    trash(&wiki.test, &wiki.world, wiki.target);
    let env = wiki.world.env();
    let opened = wiki.open(wiki.page);
    assert!(opened.heads[0].links[0].page.as_ref().unwrap().trashed);
    let for_agent = wiki
        .test
        .read(|db| open_page(db, &env, &assistant(), wiki.page))
        .unwrap();
    assert!(for_agent.heads[0].links[0].page.is_none());
}

#[test]
fn a_page_moved_to_the_trash_while_the_sources_are_fetched_takes_no_claim() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let env = world.env();
    let fetched = FetchedProposal::fetch(&test, &env, &Actor::User, pendulum(page)).unwrap();
    trash(&test, &world, page);
    let share = ModelShare::default();
    let proposed = propose_with(&test, &env, &Actor::User, fetched, &share);
    assert!(refusal(proposed).contains("in the trash"));
    assert_eq!(test.rows("claim"), 0);
}

#[test]
fn restoring_a_page_finds_what_contradicts_a_claim_taken_in_meanwhile() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let other = add(&test, "Gewicht").unwrap().id;
    integrate(&test, &world, pendulum(page));
    trash(&test, &world, page);
    let seven = weighed(&world, other, "notes/sieben.txt", "7,00", 7.0);
    integrate(&test, &world, seven);
    let env = world.env();
    let open = || test.read(|db| disagreements(db, &env, &Actor::User, None));
    assert!(open().unwrap().is_empty());
    restore(&test, &world, page);
    assert_eq!(open().unwrap().len(), 1);
}

#[test]
fn an_own_position_names_no_claim_that_rests() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let other = add(&test, "Gewicht").unwrap().id;
    let half = integrate(&test, &world, pendulum(page));
    let seven = weighed(&world, other, "notes/sieben.txt", "7,00", 7.0);
    integrate(&test, &world, seven);
    let env = world.env();
    let listed = test.read(|db| disagreements(db, &env, &Actor::User, None));
    let id = listed.unwrap()[0].disagreement.id;
    let own = Decision::OwnPosition("etwa 0,6 kg".into());
    test.write(|tx| decide(tx, &env, &Actor::User, id, own, "geschätzt"))
        .unwrap();
    let about = || {
        let shown = test.read(|db| viewpoints(db, &env, &Actor::User, "Pendel"));
        shown.unwrap()[0].own_positions[0].about.clone()
    };
    assert_eq!(about().len(), 2);
    trash(&test, &world, other);
    assert_eq!(about(), [half]);
}
