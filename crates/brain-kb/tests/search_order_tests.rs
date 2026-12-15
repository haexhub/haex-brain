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
use brain_store::wiki_repo::PageKind;
use brain_store::StoreError;
use common::*;

fn ids(views: &[ClaimView]) -> Vec<ClaimId> {
    views.iter().map(|view| view.claim.id).collect()
}

#[test]
fn ask_puts_the_claim_holding_more_words_of_the_question_first_every_time() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    let cart = integrate(&mut conn, &world, cart(&world, page));
    let pendulum = integrate(&mut conn, &world, pendulum(page));
    let question = "Welche Masse hat das Pendel?";
    let first = ask(&mut conn, &world.env(), &Actor::User, question, None).unwrap();
    assert_eq!(ids(&first.claims), vec![pendulum, cart]);
    assert!(first.gaps.is_empty());
    let again = ask(&mut conn, &world.env(), &Actor::User, question, None).unwrap();
    assert_eq!(ids(&again.claims), ids(&first.claims));
}

#[test]
fn ask_names_the_gap_when_the_wiki_holds_nothing() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    integrate(&mut conn, &world, pendulum(page));
    let answer = ask(&mut conn, &world.env(), &Actor::User, " Quarks? ", None).unwrap();
    assert!(answer.claims.is_empty());
    assert_eq!(
        answer.gaps,
        vec!["the wiki holds no claim for: Quarks?".to_owned()]
    );
}

#[test]
fn ask_and_search_keep_to_the_named_expert() {
    let (mut conn, world) = (db(), World::new());
    let physics = seed(&mut conn);
    let mechanics = add_page(
        &mut conn,
        &Actor::User,
        "Mechanik",
        "Wagen",
        PageKind::Concept,
    )
    .unwrap()
    .id;
    let pendulum = integrate(&mut conn, &world, pendulum(physics));
    let cart = integrate(&mut conn, &world, cart(&world, mechanics));
    let env = world.env();
    let answer = ask(&mut conn, &env, &Actor::User, "Masse", Some("Mechanik")).unwrap();
    assert_eq!(ids(&answer.claims), vec![cart]);
    let found = search(
        &conn,
        &env,
        &Actor::User,
        &Query::Terms("Masse".into()),
        Some("Physik"),
    );
    assert_eq!(ids(&found.unwrap()), vec![pendulum]);
}

#[test]
fn an_unknown_expert_is_an_error_not_an_empty_answer() {
    let (mut conn, world) = (db(), World::new());
    seed(&mut conn);
    let error = ask(
        &mut conn,
        &world.env(),
        &Actor::User,
        "Masse",
        Some("Chemie"),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        KbError::Store(StoreError::NotFound { what: "expert", .. })
    ));
}

#[test]
fn a_structured_search_finds_the_claim_by_subject_and_property() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    let pendulum = integrate(&mut conn, &world, pendulum(page));
    integrate(&mut conn, &world, cart(&world, page));
    let query = Query::Structured {
        subject: Atom::Surface("Pendel".into()),
        property: Some(Atom::Term("mass".into())),
        scope: Vec::new(),
    };
    let found = search(&conn, &world.env(), &Actor::User, &query, None).unwrap();
    assert_eq!(ids(&found), vec![pendulum]);
}
