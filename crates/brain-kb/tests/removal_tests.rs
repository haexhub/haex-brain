//! Permanent removal from the history (T063x, FR-061, FR-090): the user's owner action leaves a
//! removed marker in place of the content; an agent, the assistant and a removal without a reason
//! are refused before anything is written. The confirmation is the host's (haex-vault T068a).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::{ClaimId, ModelIdentityId};
use brain_kb::json::claim_json;
use brain_kb::read::where_from;
use brain_kb::removal::{removal_target, remove_permanently};
use brain_kb::KbError;
use brain_store::history_removal::RemovalTarget;
use common::*;
use rusqlite::Connection;
use uuid::Uuid;

/// Integrates the pendulum claim and returns it with the id of its source version.
fn claim_and_version(conn: &mut Connection, world: &World) -> (ClaimId, Uuid) {
    let page = seed(conn);
    let claim = integrate(conn, world, pendulum(page));
    let view = where_from(conn, &world.env(), &Actor::User, claim).unwrap();
    let version = view.origins().next().unwrap().version.id;
    (claim, version.as_uuid())
}

fn quote_json(conn: &Connection, world: &World, claim: ClaimId) -> serde_json::Value {
    let view = where_from(conn, &world.env(), &Actor::User, claim).unwrap();
    claim_json(&view)["quotes"][0].clone()
}

#[test]
fn a_removal_leaves_a_removed_marker_on_the_claim_and_cannot_be_repeated() {
    let (mut conn, world) = (db(), World::new());
    let (claim, version) = claim_and_version(&mut conn, &world);
    assert!(matches!(
        removal_target(&conn, &Actor::User, version).unwrap(),
        RemovalTarget::SourceVersion(id) if id.as_uuid() == version
    ));
    let outcome =
        remove_permanently(&mut conn, &world.env(), &Actor::User, version, "Test").unwrap();
    assert!(outcome.removed.iter().any(|m| m.id == version.to_string()));
    assert_eq!(
        quote_json(&conn, &world, claim)["removed"]["reason"],
        "Test"
    );

    let again =
        remove_permanently(&mut conn, &world.env(), &Actor::User, version, "Test").unwrap_err();
    assert!(
        matches!(&again, KbError::Invalid(why) if why.contains("was removed on")),
        "{again:?}"
    );
}

#[test]
fn an_agent_and_the_assistant_are_refused_and_nothing_is_written() {
    let (mut conn, world) = (db(), World::new());
    let (claim, version) = claim_and_version(&mut conn, &world);
    let assistant = Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(7)),
    };
    let agent = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    for actor in [assistant, agent] {
        let refused = remove_permanently(&mut conn, &world.env(), &actor, version, "Test");
        assert!(
            matches!(refused, Err(KbError::NotAllowed { .. })),
            "{refused:?}"
        );
        let refused = removal_target(&conn, &actor, version);
        assert!(
            matches!(refused, Err(KbError::NotAllowed { .. })),
            "{refused:?}"
        );
    }
    assert_eq!(count(&conn, "SELECT count(*) FROM removed_content"), 0);
    assert_eq!(quote_json(&conn, &world, claim)["text"], QUOTE);
}

#[test]
fn a_removal_without_a_reason_is_refused_and_nothing_is_written() {
    let (mut conn, world) = (db(), World::new());
    let (claim, version) = claim_and_version(&mut conn, &world);
    for blank in ["", "  "] {
        let refused = remove_permanently(&mut conn, &world.env(), &Actor::User, version, blank);
        assert!(matches!(refused, Err(KbError::Invalid(_))), "{refused:?}");
    }
    assert_eq!(count(&conn, "SELECT count(*) FROM removed_content"), 0);
    assert_eq!(quote_json(&conn, &world, claim)["text"], QUOTE);
}
