//! Listing proposals (T063m, contracts/knowledge-access.md `proposals`, FR-090, FR-091): an agent
//! and the assistant see only the proposals they made, the user sees all, each with its stage and
//! check results; an actor below `read_propose` is refused.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::ModelIdentityId;
use brain_core::intake::Stage;
use brain_kb::proposals::proposals;
use brain_kb::propose::propose;
use brain_kb::KbError;
use brain_store::db::Transactions;
use common::*;
use uuid::Uuid;

fn agent(name: &str, level: AccessLevel) -> Actor {
    Actor::agent(name, level).unwrap()
}

fn assistant() -> Actor {
    Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(7)),
    }
}

/// Proposals of two agents, the assistant and the user; returns each actor with its proposal id
/// and the stage the proposal reached.
fn proposed(test: &TestDb, world: &World) -> [(Actor, Uuid, Stage); 4] {
    let page = seed(test);
    let actors = [
        agent("helfer", AccessLevel::ReadPropose),
        agent("anderer", AccessLevel::ReadPropose),
        assistant(),
        Actor::User,
    ];
    actors.map(|actor| {
        let input = match actor {
            Actor::User => cart(world, page),
            _ => pendulum(page),
        };
        let outcome = propose(test, &world.env(), &actor, input).unwrap();
        (actor, outcome.proposal_id, outcome.stage)
    })
}

fn ids(list: &[brain_store::wiki_repo::StoredProposal]) -> Vec<Uuid> {
    list.iter().map(|p| p.id).collect()
}

#[test]
fn an_agent_sees_only_its_own_proposals_with_stage_and_check_results() {
    let (test, world) = (test_db(), World::new());
    let made = proposed(&test, &world);
    let helper = &made[0];
    let listed = test.read(|db| proposals(db, &helper.0, None)).unwrap();
    assert_eq!(ids(&listed), vec![helper.1]);
    let only = &listed[0];
    assert_eq!(only.actor, helper.0);
    assert_eq!(only.stage, Stage::Checked);
    assert_eq!(only.check_results["quote"], "passed");
    assert_eq!(only.claim_id, None);
    assert_eq!(only.rejection_reason, None);
    assert_eq!(only.proposed_at, world.clock_now());
}

#[test]
fn another_agent_name_sees_none_of_them() {
    let (test, world) = (test_db(), World::new());
    proposed(&test, &world);
    let other = agent("fremder", AccessLevel::ReadPropose);
    assert!(test
        .read(|db| proposals(db, &other, None))
        .unwrap()
        .is_empty());
}

#[test]
fn the_assistant_sees_only_its_own_proposals() {
    let (test, world) = (test_db(), World::new());
    let made = proposed(&test, &world);
    assert_eq!(
        ids(&test.read(|db| proposals(db, &assistant(), None)).unwrap()),
        vec![made[2].1]
    );
}

#[test]
fn the_user_sees_every_proposal_in_the_order_of_its_id() {
    let (test, world) = (test_db(), World::new());
    let made = proposed(&test, &world);
    let mut all: Vec<Uuid> = made.iter().map(|(_, id, _)| *id).collect();
    all.sort_by_key(|id| id.to_string());
    let listed = test.read(|db| proposals(db, &Actor::User, None)).unwrap();
    assert_eq!(ids(&listed), all);
    let user = listed.iter().find(|p| p.id == made[3].1).unwrap();
    assert_eq!(
        (user.actor.clone(), user.stage),
        (Actor::User, Stage::Integrated)
    );
    assert!(user.claim_id.is_some());
}

#[test]
fn the_stage_filter_holds() {
    let (test, world) = (test_db(), World::new());
    let made = proposed(&test, &world);
    for stage in [Stage::Checked, Stage::Integrated] {
        let mut expected: Vec<Uuid> = made
            .iter()
            .filter(|(_, _, reached)| *reached == stage)
            .map(|(_, id, _)| *id)
            .collect();
        expected.sort_by_key(|id| id.to_string());
        let listed = test
            .read(|db| proposals(db, &Actor::User, Some(stage)))
            .unwrap();
        assert_eq!(ids(&listed), expected, "{stage:?}");
        assert!(listed.iter().all(|p| p.stage == stage));
    }
    // Both stages occur, so the filter really chooses.
    assert!(made.iter().any(|(_, _, s)| *s == Stage::Checked));
    assert!(made.iter().any(|(_, _, s)| *s == Stage::Integrated));
    let helper = &made[0].0;
    assert!(test
        .read(|db| proposals(db, helper, Some(Stage::Integrated)))
        .unwrap()
        .is_empty());
    assert!(test
        .read(|db| proposals(db, &Actor::User, Some(Stage::Rejected)))
        .unwrap()
        .is_empty());
}

#[test]
fn an_agent_below_read_propose_is_refused() {
    let (test, world) = (test_db(), World::new());
    proposed(&test, &world);
    for level in [AccessLevel::Read, AccessLevel::Off] {
        let refused = test
            .read(|db| proposals(db, &agent("helfer", level), None))
            .unwrap_err();
        assert!(
            matches!(refused, KbError::NotAllowed { actor: "agent", .. }),
            "{refused}"
        );
    }
}

#[test]
fn a_rejected_proposal_is_listed_at_its_stage_with_its_reason() {
    let (test, world) = (test_db(), World::new());
    proposed(&test, &world);
    let helper = agent("helfer", AccessLevel::ReadPropose);
    let mut input = pendulum(seed_page(&test));
    input.quotes[0].text = QUOTE.replace("Schwerefeld", "Magnetfeld");
    let outcome = propose(&test, &world.env(), &helper, input).unwrap();
    assert_eq!(outcome.stage, Stage::Rejected);
    let rejected = test
        .read(|db| proposals(db, &helper, Some(Stage::Rejected)))
        .unwrap();
    assert_eq!(ids(&rejected), vec![outcome.proposal_id]);
    assert_eq!(rejected[0].rejection_reason, outcome.rejection);
    assert_eq!(
        test.read(|db| proposals(db, &helper, None)).unwrap().len(),
        2
    );
}

/// The page that [`proposed`] seeded.
fn seed_page(test: &TestDb) -> brain_core::ids::PageId {
    test.read(|db| brain_kb::pages::find_page(db, &Actor::User, "Physik", "Pendel"))
        .unwrap()
        .id
}
