use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::ClaimId;
use brain_core::intake::{Check, Stage};
use brain_store::db::Transactions;
use uuid::Uuid;

use super::*;
use crate::json::fixture::*;
use crate::read::where_from;

#[test]
fn each_check_is_named_by_its_state() {
    let checks = Checks {
        source: Check::Passed,
        quote: Check::Failed,
        validation: Check::NotRun,
        duplicate: Check::NotApplicable,
        frame: Check::UserReleased,
        contradiction: Check::Raised,
        verified_quotes: Vec::new(),
    };
    assert_eq!(
        checks_json(&checks),
        json!({
            "source": "passed", "quote": "failed", "validation": "not_run",
            "duplicate": "not_applicable", "frame": "user_released",
            "contradiction": "raised",
        })
    );
}

#[test]
fn what_was_recorded_names_its_kind_and_claim() {
    let id = ClaimId::from_uuid(Uuid::nil());
    let claim = id.to_string();
    assert_eq!(
        recorded_json(&Recorded::Rejected),
        json!({ "kind": "rejected" })
    );
    assert_eq!(
        recorded_json(&Recorded::Pending),
        json!({ "kind": "pending" })
    );
    assert_eq!(
        recorded_json(&Recorded::NewClaim(id)),
        json!({ "kind": "new_claim", "claim": claim })
    );
    assert_eq!(
        recorded_json(&Recorded::AttachedSupport { to: id }),
        json!({ "kind": "attached_support", "claim": claim })
    );
    assert_eq!(
        recorded_json(&Recorded::ReleasedExisting { to: id }),
        json!({ "kind": "released_existing", "claim": claim })
    );
}

#[test]
fn a_proposal_carries_its_stage_checks_quotes_and_claim() {
    let (test, world) = (test_db(), World::new());
    let outcome = world.propose(&test);
    let Recorded::NewClaim(id) = outcome.recorded else {
        panic!("no new claim: {:?}", outcome.rejection);
    };
    let claim = test
        .read(|db| where_from(db, &world.env(), &Actor::User, id))
        .unwrap();
    assert_eq!(
        proposal_json(&outcome, Some(&claim)),
        json!({
            "proposal": outcome.proposal_id.to_string(),
            "stage": "integrated",
            "checks": {
                "source": "passed", "quote": "passed", "validation": "passed",
                "duplicate": "passed", "frame": "passed",
                "contradiction": "passed",
            },
            "rejection": null,
            "not_integrated": null,
            "recorded": { "kind": "new_claim", "claim": id.to_string() },
            "quotes": [outcome.quotes[0].to_string()],
            "findings": [],
            "upkeep_failed": null,
            "claim": claim_json(&claim),
        })
    );
    assert_eq!(proposal_json(&outcome, None)["claim"], Value::Null);
}

#[test]
fn a_rejected_proposal_lists_each_field() {
    let rejected = StoredProposal {
        id: Uuid::nil(),
        actor: Actor::agent("helper", AccessLevel::ReadPropose).unwrap(),
        stage: Stage::Rejected,
        check_results: json!({ "source": "failed" }),
        rejection_reason: Some("source not permitted".into()),
        claim_id: None,
        proposed_at: at(START),
    };
    assert_eq!(
        proposals_json(std::slice::from_ref(&rejected)),
        json!({ "proposals": [{
            "proposal": Uuid::nil().to_string(),
            "stage": "rejected",
            "actor": { "kind": "agent", "name": "helper", "level": "read_propose" },
            "checks": { "source": "failed" },
            "rejection": "source not permitted",
            "claim": null,
            "proposed_at": START_TEXT,
        }] })
    );
}

#[test]
fn an_integrated_proposal_lists_the_claim_it_became() {
    let (test, world) = (test_db(), World::new());
    let outcome = world.propose(&test);
    let Recorded::NewClaim(id) = outcome.recorded else {
        panic!("no new claim: {:?}", outcome.rejection);
    };
    let stored = test
        .read(|db| crate::proposals::proposals(db, &Actor::User, None))
        .unwrap();
    let listed = proposals_json(&stored);
    let entry = &listed["proposals"][0];
    assert_eq!(listed["proposals"].as_array().map(Vec::len), Some(1));
    assert_eq!(entry["proposal"], json!(outcome.proposal_id.to_string()));
    assert_eq!(entry["stage"], json!("integrated"));
    assert_eq!(entry["actor"], json!({ "kind": "user" }));
    assert_eq!(entry["rejection"], Value::Null);
    assert_eq!(entry["claim"], json!(id.to_string()));
    assert_eq!(entry["checks"], stored[0].check_results);
    assert_eq!(entry["proposed_at"], json!(time(stored[0].proposed_at)));
}
