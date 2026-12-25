//! The knowledge-base facade (T032, T058, T060): proposals from any actor through the same
//! model-free intake, and reading claims with their origin (FR-011, FR-049, FR-090, FR-093).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::claim::{ClaimClass, ClaimKind, ClaimStatus, ClaimType, Position};
use brain_core::credibility::Level;
use brain_core::error::PortError;
use brain_core::intake::{Check, Content, Stage};
use brain_core::quote::ExcerptCut;
use brain_core::recheck::{RecheckState, VerifiedBy};
use brain_kb::json::claim_json;
use brain_kb::propose::propose;
use brain_kb::read::{ask, search, where_from, Query};
use brain_kb::upkeep;
use brain_kb::view::{QuoteView, Warning, QUOTED_NOTE};
use brain_kb::KbError;
use brain_sources::archive::SourcesError;
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, Recorded};
use common::*;
use serde_json::json;

fn agent(level: AccessLevel) -> Actor {
    Actor::agent("helfer", level).unwrap()
}

// ---- propose ----

#[test]
fn a_structured_claim_from_the_user_is_integrated_with_its_verified_quote_and_excerpt() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let outcome = propose(&test, &world.env(), &Actor::User, pendulum(page)).unwrap();
    assert_eq!(outcome.stage, Stage::Integrated);
    assert_eq!(outcome.rejection, None);
    let claim = new_claim(&outcome);
    let header = test.read(|db| wiki_repo::claim(db, claim)).unwrap();
    assert_eq!(
        (header.status, header.kind, header.class),
        (
            ClaimStatus::Integrated,
            ClaimKind::Fact,
            ClaimClass::Structured
        )
    );
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let origin = only_origin(&view);
    assert_eq!(origin.quote.text, QUOTE);
    assert_eq!(origin.quote.excerpt.text, PARAGRAPH);
    assert_eq!(origin.quote.excerpt.cut, ExcerptCut::Paragraph);
    assert_eq!(origin.quote.verified_on_device, DEVICE);
    assert_eq!(outcome.quotes, [origin.quote.id]);
    assert_eq!(view.credibility.level, Level::Unrated);
    assert_eq!(origin.rating.level, Level::Unrated);
    assert_eq!(world.blobs.writes(), 0, "no full copy without a request");
    assert!(origin.full_copy.is_none());
}

#[test]
fn a_quote_altered_by_one_word_is_rejected_as_not_found() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let mut input = pendulum(page);
    input.quotes[0].text = QUOTE.replace("Schwerefeld", "Magnetfeld");
    let outcome = propose(&test, &world.env(), &Actor::User, input).unwrap();
    assert_eq!(outcome.stage, Stage::Rejected);
    assert_eq!(outcome.recorded, Recorded::Rejected);
    assert!(outcome
        .rejection
        .as_deref()
        .is_some_and(|reason| reason.contains("quote not found")));
    assert_eq!(count(&test, "SELECT count(*) FROM claim"), 0);
    assert_eq!(count(&test, "SELECT count(*) FROM proposal"), 1);
}

#[test]
fn an_agent_proposal_is_checked_like_any_other_but_never_integrated() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let helper = agent(AccessLevel::ReadPropose);
    let outcome = propose(&test, &world.env(), &helper, pendulum(page)).unwrap();
    assert_eq!(outcome.stage, Stage::Checked);
    assert_eq!(outcome.recorded, Recorded::Pending);
    assert_eq!(outcome.not_integrated, None);
    assert_eq!(count(&test, "SELECT count(*) FROM claim"), 0);
    let (kind, name, level): (String, String, String) = test.row(
        "SELECT actor_kind, actor_ref, actor_level FROM proposal",
        &[],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    );
    assert_eq!(
        (kind.as_str(), name.as_str(), level.as_str()),
        ("agent", "helfer", "read_propose")
    );

    let user = propose(&test, &world.env(), &Actor::User, pendulum(page)).unwrap();
    assert_eq!(
        user.checks, outcome.checks,
        "the same checks for every actor"
    );
}

#[test]
fn an_agent_without_the_propose_level_is_refused_before_any_fetch() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    for level in [AccessLevel::Off, AccessLevel::Read] {
        let error = propose(&test, &world.env(), &agent(level), pendulum(page)).unwrap_err();
        assert!(matches!(error, KbError::NotAllowed { .. }), "{error:?}");
    }
    assert!(world.fetch.calls().is_empty());
    assert_eq!(count(&test, "SELECT count(*) FROM proposal"), 0);
}

#[test]
fn a_source_the_project_has_not_permitted_is_never_fetched() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let mut input = pendulum(page);
    input.quotes[0].source = text_source("notes/fremd.txt");
    world.serve("notes/fremd.txt", SOURCE_TEXT);
    let error = propose(&test, &world.env(), &Actor::User, input).unwrap_err();
    assert!(
        matches!(
            error,
            KbError::Sources(SourcesError::Port(PortError::NotPermitted { .. }))
        ),
        "{error:?}"
    );
    assert!(world.fetch.calls().is_empty());
    assert_eq!(count(&test, "SELECT count(*) FROM source"), 0);
}

#[test]
fn free_text_is_stored_as_a_free_text_proposal_without_a_model() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let mut input = pendulum(page);
    input.ty = ClaimType::Opinion;
    input.content = Content::FreeText("Ein Pendel ist ein schönes Gerät.".into());
    input.position = Some(Position {
        holder: "Autor".into(),
        given_on: None,
    });
    let outcome = propose(&test, &world.env(), &Actor::User, input).unwrap();
    assert_eq!(outcome.checks.validation, Check::NotApplicable);
    let header = test
        .read(|db| wiki_repo::claim(db, new_claim(&outcome)))
        .unwrap();
    assert_eq!(
        (header.class, header.kind),
        (ClaimClass::FreeText, ClaimKind::Position)
    );
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, header.id))
        .unwrap();
    assert_eq!(
        claim_json(&view)["content"],
        json!({
            "free_text": "Ein Pendel ist ein schönes Gerät.",
            "position": { "holder": "Autor", "given_on": null },
        })
    );
}

#[test]
fn a_proposal_keeps_its_extraction_and_quote_outcome_for_replay() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let origin = only_origin(&view);
    let text: String = test.one("SELECT check_results FROM proposal", &[]);
    let results: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        results["extractions"][0],
        origin.extraction.id.to_string().as_str()
    );
    assert_eq!(
        results["quotes"][0]["quote_id"],
        origin.quote.id.to_string().as_str()
    );
    assert_eq!(count(&test, "SELECT count(*) FROM source_extraction"), 1);
}

#[test]
fn a_quote_in_a_language_without_data_is_refused() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let mut input = pendulum(page);
    input.quotes[0].language = "xx".into();
    let error = propose(&test, &world.env(), &Actor::User, input).unwrap_err();
    assert!(matches!(error, KbError::Lang(_)), "{error:?}");
    assert!(world.fetch.calls().is_empty());
}

#[test]
fn an_integrated_claim_can_be_searched_at_once() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let found = test
        .read(|db| {
            search(
                db,
                &world.env(),
                &Actor::User,
                &Query::Terms("Pendel".into()),
                None,
            )
        })
        .unwrap();
    assert_eq!(
        found.iter().map(|v| v.claim.id).collect::<Vec<_>>(),
        [claim]
    );
}

// ---- where_from ----

#[test]
fn where_from_shows_quote_retrieval_details_and_verification_of_this_device() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let origin = only_origin(&view);
    assert_eq!(origin.version.retrieved_from, LOCATOR);
    assert_eq!(origin.version.retrieved_at.unix_seconds(), START);
    assert_eq!(origin.version.acquired_on_device, DEVICE);
    assert_eq!(origin.source.locator, LOCATOR);
    assert!(origin.verified_here);
    assert!(matches!(
        &origin.recheck,
        RecheckState::Verified(last) if last.by == VerifiedBy::Intake && last.device == DEVICE
    ));
    assert!(view.warnings.is_empty());
    assert!(!QUOTED_NOTE.is_empty());
}

#[test]
fn another_device_never_shows_the_quote_as_verified_there() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let view = test
        .read(|db| where_from(db, &world.env_on(OTHER_DEVICE), &Actor::User, claim))
        .unwrap();
    let origin = only_origin(&view);
    assert!(!origin.verified_here);
    assert_eq!(origin.recheck.last_success().device, DEVICE);
}

#[test]
fn reading_needs_the_read_level() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let error = test
        .read(|db| where_from(db, &world.env(), &agent(AccessLevel::Off), claim))
        .unwrap_err();
    assert!(matches!(error, KbError::NotAllowed { .. }));
    assert!(test
        .read(|db| where_from(db, &world.env(), &agent(AccessLevel::Read), claim))
        .is_ok());
}

#[test]
fn a_removed_quote_is_shown_as_removed() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let version = only_origin(
        &test
            .read(|db| where_from(db, &world.env(), &Actor::User, claim))
            .unwrap(),
    )
    .version
    .id;
    brain_store::history_removal::remove_permanently(
        &test,
        &world.blobs,
        DEVICE,
        &brain_store::history_removal::OwnerRemoval {
            actor: &Actor::User,
            reason: "Testfall",
            at: world.clock_now(),
        },
        brain_store::history_removal::RemovalTarget::SourceVersion(version),
    )
    .unwrap();
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    assert!(matches!(view.quotes[..], [QuoteView::Removed(_)]));
    assert!(!view.warnings.contains(&Warning::ToBeRechecked));
}

// ---- ask uses claims: expired ones are revalidated or warned about (FR-049) ----

/// The pendulum claim, past its validity of two years.
fn expired_claim(test: &TestDb, world: &World) -> brain_core::ids::ClaimId {
    let page = seed(test);
    let claim = integrate(test, world, pendulum(page));
    world.advance_days(731);
    claim
}

fn ask_one(test: &TestDb, env: &brain_kb::Env<'_>) -> brain_kb::view::ClaimView {
    let answer = ask(test, env, &Actor::User, "Masse Pendel", None).unwrap();
    assert_eq!(answer.claims.len(), 1, "{:?}", answer.gaps);
    answer.claims.into_iter().next().unwrap()
}

fn checks(test: &TestDb) -> i64 {
    count(test, "SELECT count(*) FROM quote_check")
}

#[test]
fn ask_revalidates_an_expired_claim_whose_source_is_permitted() {
    let (test, world) = (test_db(), World::new());
    expired_claim(&test, &world);
    let fetches = world.fetch.calls().len();
    let view = ask_one(&test, &world.env());
    assert_eq!(world.fetch.calls().len(), fetches + 1, "fetched again");
    assert_eq!(checks(&test), 1);
    assert!(!view.freshness.is_expired());
    assert!(view.warnings.is_empty(), "{:?}", view.warnings);
    assert!(matches!(
        &only_origin(&view).recheck,
        RecheckState::Verified(last) if last.by == VerifiedBy::Refetch
    ));
}

#[test]
fn ask_delivers_an_expired_claim_with_a_warning_when_its_source_is_not_permitted() {
    let (test, world) = (test_db(), World::new());
    expired_claim(&test, &world);
    let fetches = world.fetch.calls().len();
    let nothing_permitted = brain_core::ports_fakes::FakePermit::new();
    let env = brain_kb::Env {
        permit: &nothing_permitted,
        ..world.env()
    };
    let view = ask_one(&test, &env);
    assert_eq!(world.fetch.calls().len(), fetches, "nothing fetched");
    assert_eq!(checks(&test), 0);
    assert!(matches!(view.warnings[..], [Warning::Expired { .. }]));
}

#[test]
fn ask_records_an_unreachable_source_and_keeps_the_warning_and_the_excerpt() {
    let (test, world) = (test_db(), World::new());
    expired_claim(&test, &world);
    world.fetch.fail(
        LOCATOR,
        PortError::NotFound {
            port: "FetchPort",
            what: LOCATOR.into(),
        },
    );
    let view = ask_one(&test, &world.env());
    assert_eq!(checks(&test), 1);
    assert!(matches!(view.warnings[..], [Warning::Expired { .. }]));
    let origin = only_origin(&view);
    assert!(matches!(origin.recheck, RecheckState::Unreachable { .. }));
    assert!(!origin.verified_here);
    assert_eq!(origin.quote.excerpt.text, PARAGRAPH);
}

#[test]
fn ask_marks_a_claim_whose_source_changed_and_keeps_its_excerpt() {
    let (test, world) = (test_db(), World::new());
    let claim = expired_claim(&test, &world);
    world.serve(LOCATOR, &SOURCE_TEXT.replace("Nachwort.", "Anhang."));
    let view = ask_one(&test, &world.env());
    assert!(test.read(|db| wiki_repo::claim(db, claim)).unwrap().recheck);
    assert!(view.warnings.contains(&Warning::ToBeRechecked));
    assert_eq!(count(&test, "SELECT count(*) FROM source_version"), 2);
    assert_eq!(only_origin(&view).quote.excerpt.text, PARAGRAPH);

    let (source, original_version) = {
        let origin = only_origin(&view);
        (origin.source.id, origin.version.id)
    };
    let changed = test
        .read(|db| brain_store::source_repo::versions_of(db, source))
        .unwrap()
        .into_iter()
        .find(|version| version.id != original_version)
        .unwrap()
        .id;
    brain_store::history_removal::remove_permanently(
        &test,
        &world.blobs,
        DEVICE,
        &brain_store::history_removal::OwnerRemoval {
            actor: &Actor::User,
            reason: "Testfall",
            at: world.clock_now(),
        },
        brain_store::history_removal::RemovalTarget::SourceVersion(changed),
    )
    .unwrap();
    test.write(|tx| upkeep::run(tx, &world.env())).unwrap();
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let origin = only_origin(&view);
    assert!(matches!(origin.recheck, RecheckState::Unreachable { .. }));
    assert!(matches!(
        origin.removed_observations.as_slice(),
        [marker] if marker.id == changed.to_string() && marker.reason == "Testfall"
    ));
}

#[test]
fn a_successful_revalidation_lifts_the_recheck_mark_that_upkeep_set_for_age() {
    let (test, world) = (test_db(), World::new());
    let claim = expired_claim(&test, &world);
    test.write(|tx| brain_kb::upkeep::run(tx, &world.env()))
        .unwrap();
    assert!(test.read(|db| wiki_repo::claim(db, claim)).unwrap().recheck);
    let view = ask_one(&test, &world.env());
    assert!(!test.read(|db| wiki_repo::claim(db, claim)).unwrap().recheck);
    assert!(view.warnings.is_empty(), "{:?}", view.warnings);
}
