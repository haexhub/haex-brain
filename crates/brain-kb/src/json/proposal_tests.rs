use brain_core::actor::Actor;
use brain_core::ids::ClaimId;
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
        verified_quotes: Vec::new(),
    };
    assert_eq!(
        checks_json(&checks),
        json!({
            "source": "passed", "quote": "failed", "validation": "not_run",
            "duplicate": "not_applicable", "frame": "user_released",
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
            },
            "rejection": null,
            "not_integrated": null,
            "recorded": { "kind": "new_claim", "claim": id.to_string() },
            "quotes": [outcome.quotes[0].to_string()],
            "claim": claim_json(&claim),
        })
    );
    assert_eq!(proposal_json(&outcome, None)["claim"], Value::Null);
}
