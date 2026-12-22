//! The user's credibility rating of a source (T063m, FR-009, FR-044, FR-090): appended to the
//! history, never replacing a rating, shown with the claim and outranking every rule rating;
//! an agent and the assistant are refused and nothing is written.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::credibility::{Level, RatedBy, Rating};
use brain_core::ids::{ModelIdentityId, SourceId};
use brain_kb::ratings::rate_source;
use brain_kb::read::where_from;
use brain_kb::KbError;
use brain_store::db::Transactions;
use brain_store::source_repo;
use brain_store::StoreError;
use common::*;
use uuid::Uuid;

/// The integrated pendulum claim and the id of its source.
fn claim_and_source(test: &TestDb, world: &World) -> (brain_core::ids::ClaimId, SourceId) {
    let page = seed(test);
    let claim = integrate(test, world, pendulum(page));
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let source = view.origins().next().unwrap().source.id;
    (claim, source)
}

fn shown_rating(test: &TestDb, world: &World, claim: brain_core::ids::ClaimId) -> Rating {
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let rating = view.origins().next().unwrap().rating.clone();
    rating
}

fn reasons(text: &str) -> Vec<String> {
    vec![text.to_owned()]
}

#[test]
fn the_users_rating_is_added_to_the_history_and_shown_with_the_claim() {
    let (test, world) = (test_db(), World::new());
    let (claim, source) = claim_and_source(&test, &world);
    let before = test.read(|db| source_repo::ratings(db, source)).unwrap();

    let rated = test
        .write(|tx| {
            rate_source(
                tx,
                &world.env(),
                &Actor::User,
                source,
                Level::High,
                &reasons(" peer reviewed "),
            )
        })
        .unwrap();
    let expected = Rating {
        level: Level::High,
        at: world.clock_now(),
        set_by: RatedBy::User,
        reasons: reasons("peer reviewed"),
    };
    assert_eq!(rated.rating, expected);
    assert_eq!(rated.history.len(), before.len() + 1);
    assert_eq!(rated.history.last(), Some(&expected));
    assert_eq!(shown_rating(&test, &world, claim), expected);

    world.advance_days(1);
    let again = test
        .write(|tx| {
            rate_source(
                tx,
                &world.env(),
                &Actor::User,
                source,
                Level::Low,
                &reasons("retracted"),
            )
        })
        .unwrap();
    assert_eq!(again.history.len(), before.len() + 2, "nothing is replaced");
    assert_eq!(again.history[before.len()], expected);
    assert_eq!(shown_rating(&test, &world, claim).level, Level::Low);
}

#[test]
fn the_later_user_rating_wins_when_both_ratings_have_the_same_timestamp() {
    let (test, world) = (test_db(), World::new());
    let (claim, source) = claim_and_source(&test, &world);
    test.write(|tx| {
        rate_source(
            tx,
            &world.env(),
            &Actor::User,
            source,
            Level::High,
            &reasons("initial rating"),
        )
    })
    .unwrap();
    let later = test
        .write(|tx| {
            rate_source(
                tx,
                &world.env(),
                &Actor::User,
                source,
                Level::Low,
                &reasons("updated rating"),
            )
        })
        .unwrap();

    assert_eq!(later.history[later.history.len() - 2].at, later.rating.at);
    assert_eq!(later.history.last(), Some(&later.rating));
    assert_eq!(shown_rating(&test, &world, claim), later.rating);
}

#[test]
fn the_users_latest_rating_outranks_a_later_rule_rating() {
    let (test, world) = (test_db(), World::new());
    let (claim, source) = claim_and_source(&test, &world);
    test.write(|tx| {
        rate_source(
            tx,
            &world.env(),
            &Actor::User,
            source,
            Level::Medium,
            &reasons("checked by hand"),
        )
    })
    .unwrap();
    world.advance_days(1);
    let rule = world
        .rules
        .rate_publisher(Some("standards_body"), world.clock_now());
    test.write(|tx| source_repo::add_rating(tx, Uuid::new_v4(), source, &rule))
        .unwrap();
    let shown = shown_rating(&test, &world, claim);
    assert_eq!((shown.level, shown.set_by), (Level::Medium, RatedBy::User));
}

#[test]
fn an_agent_and_the_assistant_are_refused_and_nothing_is_written() {
    let (test, world) = (test_db(), World::new());
    let (_, source) = claim_and_source(&test, &world);
    let assistant = Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(7)),
    };
    let agent = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    let before = count(&test, "SELECT count(*) FROM credibility_rating");
    for actor in [assistant, agent] {
        let refused = test
            .write(|tx| {
                rate_source(
                    tx,
                    &world.env(),
                    &actor,
                    source,
                    Level::High,
                    &reasons("trust me"),
                )
            })
            .unwrap_err();
        assert!(matches!(refused, KbError::NotAllowed { .. }), "{refused}");
    }
    assert_eq!(
        count(&test, "SELECT count(*) FROM credibility_rating"),
        before
    );
}

#[test]
fn a_rating_without_a_reason_or_of_an_unknown_source_is_refused() {
    let (test, world) = (test_db(), World::new());
    let (_, source) = claim_and_source(&test, &world);
    let before = count(&test, "SELECT count(*) FROM credibility_rating");
    let blank = test
        .write(|tx| {
            rate_source(
                tx,
                &world.env(),
                &Actor::User,
                source,
                Level::High,
                &reasons("  "),
            )
        })
        .unwrap_err();
    assert!(matches!(blank, KbError::Invalid(_)), "{blank}");
    let unknown = test
        .write(|tx| {
            rate_source(
                tx,
                &world.env(),
                &Actor::User,
                SourceId::from_uuid(Uuid::from_u128(99)),
                Level::High,
                &reasons("known author"),
            )
        })
        .unwrap_err();
    assert!(
        matches!(unknown, KbError::Store(StoreError::NotFound { .. })),
        "{unknown}"
    );
    assert_eq!(
        count(&test, "SELECT count(*) FROM credibility_rating"),
        before
    );
}
