//! The words `ask` and `search` look for (FR-042): a controlled term is found by any of its
//! forms, also one of several words, and a word counts once however it is written.

mod common;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, Measure, StructuredValue, Value};
use brain_core::ids::ClaimId;
use brain_core::intake::Content;
use brain_kb::read::{ask, search, Query};
use brain_store::db::Transactions;
use common::*;

#[test]
fn search_finds_a_controlled_term_of_several_words_by_its_form_in_any_language() {
    let (test, world) = (test_db(), World::new());
    let text = "Der Wagen hat die kinetische Energie E = 4,00 J.";
    let mut input = cart(&world, seed(&test));
    world.serve(CART, text);
    input.quotes[0].text = text.to_owned();
    input.content = Content::Structured(StructuredValue::new(
        Atom::Surface("Wagen".into()),
        Some(Atom::Term("kinetic_energy".into())),
        Value::Measure(Measure {
            value: 4.0,
            unit: "J".into(),
            uncertainty: None,
        }),
    ));
    let claim = integrate(&test, &world, input);
    for terms in [
        "kinetische Energie",
        "Wagen kinetische Energie",
        "kinetic energy",
    ] {
        let found = test
            .read(|db| {
                let query = Query::Terms(terms.to_owned());
                search(db, &world.env(), &Actor::User, &query, None)
            })
            .unwrap();
        let ids: Vec<ClaimId> = found.iter().map(|view| view.claim.id).collect();
        assert_eq!(ids, [claim], "{terms}");
    }
}

#[test]
fn a_word_written_in_several_ways_counts_once_for_the_order_of_an_answer() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let wagon = integrate(&test, &world, cart(&world, page));
    let pendulum = integrate(&test, &world, length(page));
    let question = "Wagen, wagen oder Wagen? Pendel Länge";
    let answer = ask(&test, &world.env(), &Actor::User, question, None).unwrap();
    let ids: Vec<ClaimId> = answer.claims.iter().map(|view| view.claim.id).collect();
    assert_eq!(ids, [pendulum, wagon]);
}
