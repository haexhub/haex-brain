//! Order, gaps and filters of `ask` and `search` (T058, FR-042, FR-088): the same wiki and the
//! same question always give the same answer, without a model.

mod common;

use brain_core::actor::Actor;
use brain_core::claim::Atom;
use brain_core::ids::ClaimId;
use brain_kb::pages::add_page;
use brain_kb::read::{ask, search, Query};
use brain_kb::view::ClaimView;
use brain_kb::KbError;
use brain_store::db::Transactions;
use brain_store::wiki_repo::PageKind;
use brain_store::StoreError;
use common::*;

fn ids(views: &[ClaimView]) -> Vec<ClaimId> {
    views.iter().map(|view| view.claim.id).collect()
}

#[test]
fn ask_puts_the_claim_holding_more_words_of_the_question_first_every_time() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let cart = integrate(&test, &world, cart(&world, page));
    let pendulum = integrate(&test, &world, pendulum(page));
    let question = "Welche Masse hat das Pendel?";
    let first = ask(&test, &world.env(), &Actor::User, question, None).unwrap();
    assert_eq!(ids(&first.claims), vec![pendulum, cart]);
    assert!(first.gaps.is_empty());
    let again = ask(&test, &world.env(), &Actor::User, question, None).unwrap();
    assert_eq!(ids(&again.claims), ids(&first.claims));
}

#[test]
fn ask_names_the_gap_when_the_wiki_holds_nothing() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    integrate(&test, &world, pendulum(page));
    let answer = ask(&test, &world.env(), &Actor::User, " Quarks? ", None).unwrap();
    assert!(answer.claims.is_empty());
    assert_eq!(
        answer.gaps,
        vec!["the wiki holds no claim for: Quarks?".to_owned()]
    );
}

#[test]
fn ask_and_search_keep_to_the_named_expert() {
    let (test, world) = (test_db(), World::new());
    let physics = seed(&test);
    let mechanics = test
        .write(|tx| add_page(tx, &Actor::User, "Mechanik", "Wagen", PageKind::Concept))
        .unwrap()
        .id;
    let pendulum = integrate(&test, &world, pendulum(physics));
    let cart = integrate(&test, &world, cart(&world, mechanics));
    let env = world.env();
    let answer = ask(&test, &env, &Actor::User, "Masse", Some("Mechanik")).unwrap();
    assert_eq!(ids(&answer.claims), vec![cart]);
    let found = test.read(|db| {
        search(
            db,
            &env,
            &Actor::User,
            &Query::Terms("Masse".into()),
            Some("Physik"),
        )
    });
    assert_eq!(ids(&found.unwrap()), vec![pendulum]);
}

#[test]
fn an_unknown_expert_is_an_error_not_an_empty_answer() {
    let (test, world) = (test_db(), World::new());
    seed(&test);
    let error = ask(&test, &world.env(), &Actor::User, "Masse", Some("Chemie")).unwrap_err();
    assert!(matches!(
        error,
        KbError::Store(StoreError::NotFound { what: "expert", .. })
    ));
}

#[test]
fn a_structured_search_finds_the_claim_by_subject_and_property() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let pendulum = integrate(&test, &world, pendulum(page));
    integrate(&test, &world, cart(&world, page));
    let query = Query::Structured {
        subject: Atom::Surface("Pendel".into()),
        property: Some(Atom::Term("mass".into())),
        scope: Vec::new(),
    };
    let found = test
        .read(|db| search(db, &world.env(), &Actor::User, &query, None))
        .unwrap();
    assert_eq!(ids(&found), vec![pendulum]);
}
