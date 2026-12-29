//! Quickstart "Story 1", steps 1 to 7, on the facade (T063, T063k; moved from the command-line
//! tool by T063x). The proposal is read from JSON as the vault's `brain_propose` receives it, and
//! results are checked in the JSON views the vault's tools return.

mod common;

use brain_core::actor::Actor;
use brain_core::error::PortError;
use brain_core::ids::{BlobId, ClaimId, QuoteId};
use brain_core::ports::BlobPort;
use brain_kb::full_copy::add_source_keeping_full_copy;
use brain_kb::json::{
    claim_json, claims_json, full_copy_json, page_view_json, proposal_input, proposal_json,
    recheck_json,
};
use brain_kb::pages::page_view;
use brain_kb::propose::{propose, ProposalOutcome};
use brain_kb::read::{ask, quote_origin, search, where_from, Query};
use brain_kb::recheck::recheck_quote;
use brain_kb::sources::add_source;
use brain_kb::KbError;
use brain_sources::archive::SourcesError;
use brain_store::db::Transactions;
use brain_store::wiki_repo::Recorded;
use common::*;
use serde_json::{json, Value};

const CHANGED: &str = "Vorwort.\n\nEin mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.\n\nAnhang.";

/// The pendulum's mass with `quote` from the pendulum text, as the model offers it.
fn proposal(quote: &str) -> Value {
    json!({
        "expert": "Physik",
        "page": "Pendel",
        "type": "measured_value",
        "frame_independent": true,
        "structured": {
            "subject": { "kind": "surface", "value": "Pendel" },
            "property": { "kind": "term", "value": "mass" },
            "value": { "kind": "measure", "value": { "value": 0.5, "unit": "kg" } }
        },
        "quotes": [{ "source": LOCATOR, "text": quote, "language": "de" }]
    })
}

fn offer(test: &TestDb, world: &World, quote: &str) -> ProposalOutcome {
    let input = test
        .read(|db| proposal_input(db, &Actor::User, &proposal(quote)))
        .unwrap();
    propose(test, &world.env(), &Actor::User, input).unwrap()
}

fn claim_view(test: &TestDb, world: &World, claim: ClaimId) -> Value {
    claim_json(
        &test
            .read(|db| where_from(db, &world.env(), &Actor::User, claim))
            .unwrap(),
    )
}

/// Steps 1 and 2: the page, then the proposal; returns the claim and the outcome's view.
fn integrated_claim(test: &TestDb, world: &World) -> (ClaimId, Value) {
    seed(test);
    let outcome = offer(test, world, QUOTE);
    let claim = new_claim(&outcome);
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    (claim, proposal_json(&outcome, Some(&view)))
}

fn recheck_view(test: &TestDb, world: &World, quote: QuoteId) -> Value {
    recheck_quote(test, &world.env(), &Actor::User, quote).unwrap();
    recheck_json(
        &test
            .read(|db| quote_origin(db, &world.env(), &Actor::User, quote))
            .unwrap(),
    )
}

#[test]
fn step_1_2_a_quoted_claim_is_integrated_with_its_excerpt_unrated_and_without_files() {
    let (test, world) = (test_db(), World::new());
    let (_, outcome) = integrated_claim(&test, &world);
    assert_eq!(outcome["stage"], "integrated");
    assert_eq!(outcome["checks"]["quote"], "passed");
    let claim = &outcome["claim"];
    assert_eq!(claim["credibility"]["level"], "unrated");
    let quote = &claim["quotes"][0];
    assert_eq!(quote["text"], QUOTE);
    assert_eq!(quote["verified"], true);
    assert_eq!(quote["source"]["rating"], "unrated");
    let excerpt = quote["excerpt"]["text"].as_str().unwrap();
    assert_eq!(excerpt, PARAGRAPH);
    assert!(excerpt.contains(QUOTE) && excerpt.chars().count() <= 1500);
    assert_eq!(quote["excerpt"]["cut"], "paragraph");
    assert_eq!(world.blobs.writes(), 0, "no file without a full copy");
}

#[test]
fn step_3_a_quote_altered_by_one_word_is_rejected_as_not_found() {
    let (test, world) = (test_db(), World::new());
    integrated_claim(&test, &world);
    let outcome = offer(&test, &world, &QUOTE.replace("mathematisches", "einfaches"));
    assert_eq!(outcome.recorded, Recorded::Rejected);
    let outcome = proposal_json(&outcome, None);
    assert_eq!(outcome["stage"], "rejected");
    let reason = outcome["rejection"].as_str().unwrap();
    assert!(reason.contains("quote not found"), "{reason}");
}

#[test]
fn step_4_where_from_gives_quote_excerpt_offsets_fingerprint_and_retrieval_time() {
    let (test, world) = (test_db(), World::new());
    let (claim, _) = integrated_claim(&test, &world);
    let view = claim_view(&test, &world, claim);
    let quote = &view["quotes"][0];
    assert_eq!(quote["text"], QUOTE);
    assert_eq!(quote["excerpt"]["text"], PARAGRAPH);
    assert_eq!(quote["excerpt"]["start"], 9);
    assert!(quote["excerpt"]["end"].as_u64().unwrap() > 9);
    let version = &quote["version"];
    let original = BlobId::of(SOURCE_TEXT.as_bytes());
    assert_eq!(version["original_hash"], original.as_str());
    assert_eq!(version["byte_size"], SOURCE_TEXT.len());
    assert_eq!(version["content_type"], "text/plain");
    assert!(version["retrieved_at"].as_str().unwrap().starts_with("20"));
    assert!(!quote["extraction"]["text_hash"]
        .as_str()
        .unwrap()
        .is_empty());
    let state = quote["recheck"].as_str().unwrap();
    assert!(state.starts_with("verified on "), "{state}");
}

#[test]
fn an_empty_knowledge_base_answers_with_a_gap_and_the_claim_is_found_after_intake() {
    let (test, world) = (test_db(), World::new());
    let answer = ask(&test, &world.env(), &Actor::User, "Masse Pendel", None).unwrap();
    let answer = claims_json(&answer.claims, &answer.gaps);
    assert_eq!(answer["claims"].as_array().unwrap().len(), 0);
    assert_eq!(
        answer["gaps"][0],
        "the wiki holds no claim for: Masse Pendel"
    );
    let (claim, _) = integrated_claim(&test, &world);
    let answer = ask(&test, &world.env(), &Actor::User, "Masse Pendel", None).unwrap();
    assert_eq!(answer.claims[0].claim.id, claim);
    let terms = Query::Terms("Masse".into());
    let found = test
        .read(|db| search(db, &world.env(), &Actor::User, &terms, None))
        .unwrap();
    assert_eq!(found[0].claim.id, claim);
}

#[test]
fn a_source_that_is_not_permitted_is_refused() {
    let (test, world) = (test_db(), World::new());
    world.serve("notes/fremd.txt", SOURCE_TEXT);
    let refused = add_source(
        &test,
        &world.env(),
        &Actor::User,
        &text_source("notes/fremd.txt"),
    )
    .unwrap_err();
    assert!(
        matches!(
            refused,
            KbError::Sources(SourcesError::Port(PortError::NotPermitted { .. }))
        ),
        "{refused:?}"
    );
    add_source(&test, &world.env(), &Actor::User, &text_source(LOCATOR)).unwrap();
    assert_eq!(count(&test, "SELECT count(*) FROM source"), 1);
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn a_page_lists_its_claims() {
    let (test, world) = (test_db(), World::new());
    let (claim, outcome) = integrated_claim(&test, &world);
    let page = outcome["claim"]["page"]["id"].as_str().unwrap();
    let page = brain_core::ids::PageId::from_uuid(page.parse().unwrap());
    let view = page_view_json(&test.read(|db| page_view(db, &Actor::User, page)).unwrap());
    assert_eq!(view["page"]["title"], "Pendel");
    assert_eq!(view["claims"][0]["id"], claim.to_string());
    assert_eq!(view["claims"][0]["status"], "integrated");
}

/// Steps 5 and 6 on one claim: the claim and its quote.
fn quoted(test: &TestDb, world: &World) -> (ClaimId, QuoteId) {
    let (claim, outcome) = integrated_claim(test, world);
    let quote = outcome["claim"]["quotes"][0]["id"].as_str().unwrap();
    (claim, QuoteId::from_uuid(quote.parse().unwrap()))
}

#[test]
fn step_5_a_changed_source_gives_a_second_version_and_marks_the_claim() {
    let (test, world) = (test_db(), World::new());
    let (claim, quote) = quoted(&test, &world);
    world.serve(LOCATOR, CHANGED);
    let rechecked = recheck_view(&test, &world, quote);
    assert_eq!(rechecked["verified"], false);
    let changed = BlobId::of(CHANGED.as_bytes());
    let state = rechecked["recheck"].as_str().unwrap();
    assert!(
        state.contains(&format!("source changed to version {changed}")),
        "{state}"
    );
    assert_eq!(count(&test, "SELECT count(*) FROM source_version"), 2);
    let view = claim_view(&test, &world, claim);
    assert_eq!(view["recheck"], true);
    assert!(view["warnings"]
        .as_array()
        .unwrap()
        .contains(&Value::from("to be rechecked")));
    let quote = &view["quotes"][0];
    let original = BlobId::of(SOURCE_TEXT.as_bytes());
    assert_eq!(quote["version"]["original_hash"], original.as_str());
    assert_eq!(quote["version"]["byte_size"], SOURCE_TEXT.len());
    assert_eq!(quote["excerpt"]["text"], PARAGRAPH);
}

#[test]
fn step_6_a_removed_source_shows_its_last_verification_and_keeps_the_excerpt() {
    let (test, world) = (test_db(), World::new());
    let (claim, quote) = quoted(&test, &world);
    let original = BlobId::of(SOURCE_TEXT.as_bytes());
    let intake = claim_view(&test, &world, claim)["quotes"][0]["recheck"].clone();
    let intake = intake.as_str().unwrap();
    world.fetch.fail(
        LOCATOR,
        PortError::NotFound {
            port: "FetchPort",
            what: LOCATOR.into(),
        },
    );
    let rechecked = recheck_view(&test, &world, quote);
    let expected = format!("{intake}, original no longer reachable");
    assert!(expected.contains(&format!("against version {original}")));
    assert_eq!(rechecked["recheck"], expected.as_str());
    assert_eq!(rechecked["verified"], false);
    assert_eq!(rechecked["excerpt"]["text"], PARAGRAPH);
}

#[test]
fn steps_4_to_6_on_one_quote_each_refetch_shows_the_latest_check() {
    let (test, world) = (test_db(), World::new());
    let (_, quote) = quoted(&test, &world);
    let verified = recheck_view(&test, &world, quote);
    assert_eq!(verified["verified"], true);
    assert_eq!(verified["verified_here"], true);

    world.serve(LOCATOR, CHANGED);
    let changed = recheck_view(&test, &world, quote);
    let state = changed["recheck"].as_str().unwrap();
    assert!(state.starts_with("to be rechecked since "), "{state}");
    assert!(state.contains("source changed to version "), "{state}");
    assert_eq!(changed["excerpt"]["text"], PARAGRAPH, "the excerpt stays");

    world.fetch.fail(
        LOCATOR,
        PortError::NotFound {
            port: "FetchPort",
            what: LOCATOR.into(),
        },
    );
    let gone = recheck_view(&test, &world, quote);
    let state = gone["recheck"].as_str().unwrap();
    assert!(state.ends_with(", original no longer reachable"), "{state}");
    assert_eq!(gone["verified"], false);
    assert_eq!(gone["excerpt"]["text"], PARAGRAPH);
}

#[test]
fn step_7_only_a_source_added_with_keep_full_copy_has_a_copy_and_a_location_report() {
    let (test, world) = (test_db(), World::new());
    let (kept, plain) = ("notes/wagen.txt", "notes/kugel.txt");
    let (kept_text, plain_text) = (
        "Der Wagen hat die Masse m = 2,00 kg.\n",
        "Die Kugel hat die Masse m = 0,10 kg.\n",
    );
    for (locator, text) in [(kept, kept_text), (plain, plain_text)] {
        world.permit.allow(locator);
        world.serve(locator, text);
    }
    add_source(&test, &world.env(), &Actor::User, &text_source(plain)).unwrap();
    assert_eq!(world.blobs.writes(), 0);
    let result =
        add_source_keeping_full_copy(&test, &world.env(), &Actor::User, &text_source(kept))
            .unwrap();
    assert_eq!(full_copy_json(&result.outcome)["made"], true);
    let (kept, plain) = (
        BlobId::of(kept_text.as_bytes()),
        BlobId::of(plain_text.as_bytes()),
    );
    assert!(world.blobs.exists(&kept).unwrap());
    assert!(!world.blobs.exists(&plain).unwrap());
    assert_eq!(world.blobs.len(), 1, "only the kept source has a file");
    let report = |hash: &BlobId| {
        count(
            &test,
            &format!(
                "SELECT count(*) FROM archive_location_report WHERE sha256 = '{hash}' AND present = 1"
            ),
        )
    };
    assert_eq!(report(&kept), 1);
    assert_eq!(report(&plain), 0);
}

#[test]
fn vault_pilot_files_give_one_disagreement_through_the_chat_input() {
    let (test, world) = (test_db(), World::new());
    seed(&test);
    let sources = [
        (
            "messung-a.txt",
            include_str!("../../../evals/vault-pilot/messung-a.txt"),
            0.5,
        ),
        (
            "messung-b.txt",
            include_str!("../../../evals/vault-pilot/messung-b.txt"),
            0.7,
        ),
    ];
    for (path, text, kg) in sources {
        world.permit.allow(path);
        world.serve(path, text);
        let mut payload = proposal(text.trim());
        payload["quotes"][0]["source"] = json!(path);
        payload["structured"]["value"]["value"]["value"] = json!(kg);
        let input = test
            .read(|db| proposal_input(db, &Actor::User, &payload))
            .unwrap();
        integrate(&test, &world, input);
    }
    let answer = ask(&test, &world.env(), &Actor::User, "Masse", Some("Physik")).unwrap();
    assert_eq!(answer.claims.len(), 2);
    for (path, text, _) in sources {
        let view = answer
            .claims
            .iter()
            .find(|view| only_origin(view).source.locator == path)
            .unwrap();
        assert_eq!(only_origin(view).quote.text, text.trim());
        assert_eq!(view.disagreements.len(), 1);
    }
    assert_eq!(
        answer.claims[0].disagreements[0].id,
        answer.claims[1].disagreements[0].id
    );
}
