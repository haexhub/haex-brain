//! What the JSON of a claim tells a reader beyond its text: a fact the user released (FR-058),
//! an inferred frame (FR-068), the last successful and the failed check (FR-093, FR-098) and the
//! chain to the primary source (contracts/knowledge-access.md, `where_from`).

mod common;

use brain_core::actor::Actor;
use brain_core::claim::FactRelease;
use brain_core::error::PortError;
use brain_core::ids::{ClaimId, SourceId};
use brain_core::intake::{Content, FrameBasis, FrameLink};
use brain_kb::json::claim_json;
use brain_kb::pages::add_page;
use brain_kb::read::where_from;
use brain_kb::recheck::recheck_quote;
use brain_kb::sources::add_source;
use brain_store::db::Transactions;
use brain_store::source_repo;
use brain_store::wiki_repo::PageKind;
use common::*;
use serde_json::{json, Value};

fn shown(test: &TestDb, world: &World, claim: ClaimId) -> Value {
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    claim_json(&view)
}

#[test]
fn a_fact_the_user_released_is_told_apart_from_a_checked_one() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let checked = integrate(&test, &world, pendulum(page));
    let mut input = pendulum(page);
    input.content = Content::FreeText("Das Pendel wird ausgelenkt.".into());
    input.release = FactRelease::UserReleased;
    let released = integrate(&test, &world, input);

    let checked = shown(&test, &world, checked);
    assert_eq!(checked["fact_release"], "none");
    assert_eq!(checked["evidence_status"], "single_source");
    let released = shown(&test, &world, released);
    assert_eq!(released["kind"], "fact");
    assert_eq!(released["fact_release"], "user_released");
}

#[test]
fn each_frame_says_whether_the_source_states_it() {
    let (test, world) = (test_db(), World::new());
    let mut input = pendulum(seed(&test));
    let frame = |title: &str, basis| FrameLink {
        frame: test
            .write(|tx| add_page(tx, &Actor::User, "Physik", title, PageKind::Frame))
            .unwrap()
            .id,
        basis,
    };
    let stated = frame("Klassische Mechanik", FrameBasis::StatedBySource);
    let inferred = frame("Kleine Winkel", FrameBasis::Inferred);
    input.frame_independent = false;
    input.frames = vec![stated, inferred];
    let claim = integrate(&test, &world, input);

    let frames = shown(&test, &world, claim)["frames"].clone();
    let frames = frames.as_array().unwrap();
    assert_eq!(frames.len(), 2);
    for (link, basis) in [(stated, "stated_by_source"), (inferred, "inferred")] {
        let expected = json!({ "frame": link.frame.to_string(), "basis": basis });
        assert!(frames.contains(&expected), "{frames:?}");
    }
}

#[test]
fn an_unreachable_source_shows_the_last_success_and_the_failed_attempt() {
    let (test, world) = (test_db(), World::new());
    let claim = integrate(&test, &world, pendulum(seed(&test)));
    let quote = shown(&test, &world, claim)["quotes"][0].clone();
    assert_eq!(
        quote["last_verified"],
        json!({
            "at": "2027-01-15T08:00:00Z",
            "device": DEVICE,
            "version": quote["version"]["id"],
            "original_hash": quote["version"]["original_hash"],
            "by": "intake",
        })
    );
    assert_eq!(quote["failed_attempt_at"], Value::Null);

    world.advance_days(1);
    world.fetch.fail(
        LOCATOR,
        PortError::NotFound {
            port: "FetchPort",
            what: LOCATOR.into(),
        },
    );
    let id = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .map(|view| only_origin(&view).quote.id)
        .unwrap();
    recheck_quote(&test, &world.env(), &Actor::User, id).unwrap();
    let failed = &shown(&test, &world, claim)["quotes"][0];
    assert_eq!(failed["last_verified"], quote["last_verified"]);
    assert_eq!(failed["failed_attempt_at"], "2027-01-16T08:00:00Z");
}

#[test]
fn a_quote_names_the_whole_chain_to_the_primary_source_nearest_first() {
    let (test, world) = (test_db(), World::new());
    let claim = integrate(&test, &world, pendulum(seed(&test)));
    let source = |locator: &str| -> SourceId {
        world.permit.allow(locator);
        world.serve(locator, locator);
        let request = text_source(locator);
        add_source(&test, &world.env(), &Actor::User, &request)
            .unwrap()
            .source
            .id
    };
    let (report, primary) = (source("notes/bericht.txt"), source("notes/original.txt"));
    let cited = add_source(&test, &world.env(), &Actor::User, &text_source(LOCATOR))
        .unwrap()
        .source
        .id;
    for (from, to) in [(cited, report), (report, primary), (primary, cited)] {
        test.write(|tx| source_repo::add_relies_on(tx, from, to))
            .unwrap();
    }
    assert_eq!(
        shown(&test, &world, claim)["quotes"][0]["primary_chain"],
        json!([
            { "id": report.to_string(), "locator": "notes/bericht.txt" },
            { "id": primary.to_string(), "locator": "notes/original.txt" },
        ])
    );
}
