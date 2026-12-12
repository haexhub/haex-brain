use super::*;
use crate::ids::ModelIdentityId;

fn assistant() -> Actor {
    Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(uuid::Uuid::nil()),
    }
}

#[test]
fn user_and_assistant_can_read_and_propose() {
    for actor in [Actor::User, assistant()] {
        assert!(actor.may_read());
        assert!(actor.may_propose());
    }
}

#[test]
fn agent_is_limited_by_its_granted_level() {
    let off = Actor::agent("scout", AccessLevel::Off).unwrap();
    let read = Actor::agent("scout", AccessLevel::Read).unwrap();
    let propose = Actor::agent("scout", AccessLevel::ReadPropose).unwrap();

    assert!(!off.may_read());
    assert!(!off.may_propose());
    assert!(read.may_read());
    assert!(!read.may_propose());
    assert!(propose.may_read());
    assert!(propose.may_propose());
}

#[test]
fn agent_requires_a_name() {
    assert!(Actor::agent("", AccessLevel::Read).is_err());
    assert!(Actor::agent("   ", AccessLevel::Read).is_err());
}

#[test]
fn only_the_user_may_decide() {
    // FR-090: other agents never integrate, rate, decide, remove or export.
    assert!(Actor::User.may_decide());
    assert!(!assistant().may_decide());
    assert!(!Actor::agent("scout", AccessLevel::ReadPropose)
        .unwrap()
        .may_decide());
}

#[test]
fn kind_names_are_stable() {
    assert_eq!(Actor::User.kind(), "user");
    assert_eq!(assistant().kind(), "assistant");
    assert_eq!(
        Actor::agent("a", AccessLevel::Read).unwrap().kind(),
        "agent"
    );
}

#[test]
fn level_is_ordered() {
    assert!(AccessLevel::Off < AccessLevel::Read);
    assert!(AccessLevel::Read < AccessLevel::ReadPropose);
}

#[test]
fn actor_round_trips_through_json_with_snake_case_levels() {
    let actor = Actor::agent("scout", AccessLevel::ReadPropose).unwrap();
    let json = serde_json::to_string(&actor).unwrap();
    assert!(json.contains("read_propose"));
    assert_eq!(serde_json::from_str::<Actor>(&json).unwrap(), actor);
    assert_eq!(
        serde_json::from_str::<Actor>(&serde_json::to_string(&assistant()).unwrap()).unwrap(),
        assistant()
    );
}
