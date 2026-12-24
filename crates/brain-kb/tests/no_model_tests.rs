//! The knowledge base needs no model (T128, FR-088, SC-035): its read, search, check and history
//! operations and a structured proposal run with no model port in the process, and neither this
//! crate nor the crates it builds on depend on `brain-run`, the crate that owns the model port.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_kb::page_search::ask_with_prose;
use brain_kb::page_text::{open_page, page_history, save_page_text};
use brain_kb::propose::propose;
use brain_kb::read::{ask, quote_origin, search, where_from, Query};
use brain_kb::recheck::recheck_quote;
use brain_store::db::Transactions;
use common::*;

const MANIFESTS: [(&str, &str); 4] = [
    ("brain-kb", include_str!("../Cargo.toml")),
    ("brain-core", include_str!("../../brain-core/Cargo.toml")),
    ("brain-store", include_str!("../../brain-store/Cargo.toml")),
    (
        "brain-sources",
        include_str!("../../brain-sources/Cargo.toml"),
    ),
];

#[test]
fn no_crate_of_the_knowledge_base_depends_on_brain_run() {
    for (name, manifest) in MANIFESTS {
        assert!(
            !manifest.contains("brain-run"),
            "{name} must not depend on brain-run"
        );
    }
}

#[test]
fn the_facade_names_no_model_port() {
    for (name, source) in [
        ("env.rs", include_str!("../src/env.rs")),
        ("read.rs", include_str!("../src/read.rs")),
        ("propose.rs", include_str!("../src/propose.rs")),
    ] {
        assert!(!source.contains("ModelPort"), "{name} names a model port");
    }
}

#[test]
fn reading_searching_checking_history_and_a_structured_proposal_work_without_a_model() {
    // The world holds no model port: the facade has none to call.
    let (test, world) = (test_db(), World::new());
    let env = world.env();
    let page = seed(&test);
    let helper = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();

    let outcome = propose(&test, &env, &Actor::User, pendulum(page)).unwrap();
    let claim = new_claim(&outcome);
    propose(&test, &env, &helper, cart(&world, page)).unwrap();

    let answer = ask(&test, &env, &Actor::User, "Masse", None).unwrap();
    assert_eq!(answer.claims.len(), 1);
    let found = test
        .read(|db| search(db, &env, &helper, &Query::Terms("Masse".into()), None))
        .unwrap();
    assert_eq!(found.len(), 1);
    let view = test
        .read(|db| where_from(db, &env, &helper, claim))
        .unwrap();
    let quote = only_origin(&view).quote.id;
    test.read(|db| quote_origin(db, &env, &helper, quote))
        .unwrap();
    recheck_quote(&test, &env, &helper, quote).unwrap();

    save_page_text(&test, &env, &Actor::User, page, "Das Pendel.", "x", None).unwrap();
    test.read(|db| open_page(db, &env, &helper, page)).unwrap();
    assert_eq!(
        test.read(|db| page_history(db, &helper, page))
            .unwrap()
            .len(),
        1
    );
    ask_with_prose(&test, &env, &helper, "Pendel", None).unwrap();
}
