//! What a response carries and withholds (T127, FR-076, FR-089, FR-092, SC-036): text from a
//! third-party source is marked as quoted data with the fixed note; every quoted source states
//! its license, a known one by name and an unknown one as `unknown`, never an assumed one; the
//! quote and its evidence excerpt are withheld, with a statement, from an agent only when a
//! known license forbids quotation; the user and the assistant see everything; no response
//! holds a full copy.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::claim::{Atom, Position, Value as ClaimValue};
use brain_core::ids::{ClaimId, ModelIdentityId, SourceId};
use brain_core::intake::Content;
use brain_core::package::license::{KnownLicense, LicenseStatus};
use brain_kb::full_copy::keep_full_copy;
use brain_kb::json::claim_json;
use brain_kb::page_text::{open_page, ReferenceState};
use brain_kb::read::{ask, quote_origin, search, where_from, Query};
use brain_kb::view::{ClaimView, QuoteView, QUOTED_NOTE};
use brain_store::db::Transactions;
use brain_store::source_repo;
use common::*;
use serde_json::Value;
use uuid::Uuid;

fn agent() -> Actor {
    Actor::agent("helfer", AccessLevel::Read).unwrap()
}

fn assistant() -> Actor {
    Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(7)),
    }
}

fn license(name: &str, allows_quotation: bool) -> LicenseStatus {
    LicenseStatus::Known(KnownLicense {
        name: name.to_owned(),
        allows_redistribution: allows_quotation,
        allows_quotation,
        requires_attribution: false,
        requires_share_alike: false,
    })
}

struct Fixture {
    test: TestDb,
    world: World,
    claim: ClaimId,
    source: SourceId,
}

fn fixture() -> Fixture {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let source = only_origin(&view).source.id;
    Fixture {
        test,
        world,
        claim,
        source,
    }
}

fn set_license(f: &Fixture, status: &LicenseStatus) {
    f.test
        .write(|tx| source_repo::set_license(tx, f.source, status, None))
        .unwrap();
}

fn card(f: &Fixture, actor: &Actor) -> ClaimView {
    f.test
        .read(|db| where_from(db, &f.world.env(), actor, f.claim))
        .unwrap()
}

fn quote_json(view: &ClaimView) -> Value {
    claim_json(view)["quotes"][0].clone()
}

#[test]
fn third_party_text_in_a_response_carries_the_fixed_note() {
    let f = fixture();
    let shown = quote_json(&card(&f, &agent()));
    assert_eq!(shown["note"], QUOTED_NOTE);
    assert_eq!(shown["text"], QUOTE);
    assert_eq!(shown["excerpt"]["text"], PARAGRAPH);
}

#[test]
fn every_quoted_source_states_its_license_and_an_unknown_one_is_never_assumed() {
    let f = fixture();
    let unknown = quote_json(&card(&f, &agent()));
    assert_eq!(unknown["source"]["license"]["status"], "unknown");
    assert!(unknown["source"]["license"]["name"].is_null());
    assert_eq!(unknown["text"], QUOTE, "an unknown license blocks nothing");
    assert!(unknown["withheld"].is_null());

    set_license(&f, &license("CC-BY-4.0", true));
    let known = quote_json(&card(&f, &agent()));
    assert_eq!(known["source"]["license"]["status"], "known");
    assert_eq!(known["source"]["license"]["name"], "CC-BY-4.0");
    assert_eq!(
        known["text"], QUOTE,
        "a license that allows quotation blocks nothing"
    );
}

#[test]
fn a_known_license_that_forbids_quotation_withholds_quote_and_excerpt_from_an_agent() {
    let f = fixture();
    set_license(&f, &license("Alle Rechte vorbehalten", false));
    let view = card(&f, &agent());
    let shown = quote_json(&view);

    assert!(shown["text"].is_null());
    assert!(shown["excerpt"]["text"].is_null());
    let statement = shown["withheld"].as_str().unwrap();
    assert!(statement.contains("Alle Rechte vorbehalten"), "{statement}");
    assert!(statement.contains("quote"), "{statement}");
    assert_eq!(
        shown["source"]["license"]["name"],
        "Alle Rechte vorbehalten"
    );
    assert_eq!(shown["note"], QUOTED_NOTE);
    // What says where it comes from stays.
    assert_eq!(shown["source"]["locator"], LOCATOR);
    assert!(shown["version"]["original_hash"].is_string());
    // The claim itself stays: it states a fact, not the words of the source.
    assert!(!claim_json(&view)["content"].is_null());
    let text = claim_json(&view).to_string();
    assert!(!text.contains("mathematisches Pendel"), "{text}");
}

#[test]
fn claim_content_that_repeats_the_withheld_words_is_withheld_too() {
    let mut text_value = mass(0.5);
    text_value.value = ClaimValue::Text(QUOTE.to_owned());
    let mut steps_value = mass(0.5);
    steps_value.value = ClaimValue::Steps(vec!["Messen.".to_owned(), QUOTE.to_lowercase()]);
    // Split over the steps, so that no single step holds three words.
    let mut split_steps = mass(0.5);
    let words: Vec<&str> = QUOTE.split(' ').take(6).collect();
    split_steps.value = ClaimValue::Steps(words.chunks(2).map(|pair| pair.join(" ")).collect());
    let mut subject = mass(0.5);
    subject.subject = Atom::Surface(QUOTE.to_owned());
    let mut scope = mass(0.5);
    scope.scope = vec![Atom::Surface(QUOTE.to_owned())];
    let mut holder = mass(0.5);
    holder.position = Some(Position {
        holder: QUOTE.to_owned(),
        given_on: None,
    });
    for content in [
        Content::Structured(split_steps),
        Content::Structured(subject),
        Content::Structured(scope),
        Content::Structured(holder),
        Content::FreeText(format!("Laut Quelle: {QUOTE}")),
        Content::Structured(text_value),
        Content::Structured(steps_value),
    ] {
        let f = fixture();
        set_license(&f, &license("Alle Rechte vorbehalten", false));
        let mut view = card(&f, &Actor::User);
        view.content = Some(content);

        let shown = claim_json(&view.clone().for_actor(&agent()));
        assert!(shown["content"].is_null());
        assert!(shown["content_withheld"].is_string());
        assert!(!shown.to_string().contains("mathematisches"), "{shown}");

        for actor in [Actor::User, assistant()] {
            let shown = claim_json(&view.clone().for_actor(&actor));
            assert!(!shown["content"].is_null());
            assert!(shown["content_withheld"].is_null());
        }
    }
}

#[test]
fn free_text_whose_holder_repeats_the_withheld_words_is_withheld_with_its_holder() {
    let f = fixture();
    set_license(&f, &license("Alle Rechte vorbehalten", false));
    let mut view = card(&f, &Actor::User);
    view.content = Some(Content::FreeText("Eigene Worte.".to_owned()));
    view.position = Some(Position {
        holder: QUOTE.to_owned(),
        given_on: None,
    });

    let shown = view.clone().for_actor(&agent());
    assert!(shown.content_withheld.is_some());
    assert_eq!((shown.content, shown.position), (None, None));
    assert!(view.for_actor(&assistant()).position.is_some());
}

#[test]
fn claim_content_in_own_words_stays_under_a_forbidding_license() {
    let f = fixture();
    set_license(&f, &license("Alle Rechte vorbehalten", false));
    let mut view = card(&f, &Actor::User);
    view.content = Some(Content::FreeText(
        "Das Gewicht am Faden wiegt ein halbes Kilogramm.".to_owned(),
    ));
    let shown = claim_json(&view.for_actor(&agent()));
    assert!(!shown["content"]["free_text"].is_null());
    assert!(shown["content_withheld"].is_null());
}

#[test]
fn the_user_and_the_assistant_are_not_subject_to_the_withhold_rule() {
    let f = fixture();
    set_license(&f, &license("Alle Rechte vorbehalten", false));
    for actor in [Actor::User, assistant()] {
        let shown = quote_json(&card(&f, &actor));
        assert_eq!(shown["text"], QUOTE);
        assert_eq!(shown["excerpt"]["text"], PARAGRAPH);
        assert!(shown["withheld"].is_null());
    }
}

#[test]
fn ask_search_where_from_and_quote_origin_all_withhold_from_an_agent() {
    let f = fixture();
    set_license(&f, &license("Alle Rechte vorbehalten", false));
    let (env, agent) = (f.world.env(), agent());
    let asked = ask(&f.test, &env, &agent, "Masse", None).unwrap();
    let searched = f
        .test
        .read(|db| search(db, &env, &agent, &Query::Terms("Masse".into()), None))
        .unwrap();
    for views in [asked.claims, searched, vec![card(&f, &agent)]] {
        assert_eq!(views.len(), 1);
        let origin = views[0].origins().next().unwrap();
        assert!(origin.quote.text.is_empty());
        assert!(origin.quote.excerpt.text.is_empty());
        assert!(origin.withheld.is_some());
    }
    let quote = card(&f, &Actor::User).origins().next().unwrap().quote.id;
    let QuoteView::Present(origin) = f
        .test
        .read(|db| quote_origin(db, &env, &agent, quote))
        .unwrap()
    else {
        panic!("the quote is present");
    };
    assert!(origin.quote.text.is_empty() && origin.withheld.is_some());
}

#[test]
fn a_claim_card_on_a_page_withholds_from_an_agent_like_any_other() {
    let f = fixture();
    set_license(&f, &license("Alle Rechte vorbehalten", false));
    let page = f
        .test
        .read(|db| brain_kb::read::where_from(db, &f.world.env(), &Actor::User, f.claim))
        .unwrap()
        .page
        .id;
    page_version(
        &f.test,
        page,
        1,
        None,
        &format!("Siehe ![[claim:{}]]\n", f.claim),
    );
    for (actor, withheld) in [(agent(), true), (Actor::User, false)] {
        let opened = f
            .test
            .read(|db| open_page(db, &f.world.env(), &actor, page))
            .unwrap();
        let ReferenceState::Present(view) = &opened.heads[0].references[0].state else {
            panic!("the claim exists");
        };
        let origin = view.origins().next().unwrap();
        assert_eq!(origin.withheld.is_some(), withheld);
        assert_eq!(origin.quote.text.is_empty(), withheld);
    }
}

#[test]
fn a_response_holds_the_quote_and_its_excerpt_and_never_a_full_copy() {
    let f = fixture();
    f.test
        .write(|tx| source_repo::set_license(tx, f.source, &license("CC-BY-4.0", true), None))
        .unwrap();
    keep_full_copy(&f.test, &f.world.env(), &Actor::User, f.source).unwrap();
    let shown = claim_json(&card(&f, &agent())).to_string();
    // The copy holds "Vorwort." and "Nachwort."; the excerpt holds only its own paragraph.
    assert!(shown.contains("mathematisches Pendel"));
    assert!(!shown.contains("Vorwort"), "{shown}");
    assert!(!shown.contains("Nachwort"), "{shown}");
    assert!(shown.contains("\"full_copy\""), "only where the copy is");
}
