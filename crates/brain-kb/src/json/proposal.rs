//! The JSON view of a proposal's outcome: its stage, the state of each intake check, what was
//! recorded, the accepted quotes and the claim it became or supports.

use brain_core::intake::{Check, Checks};
use brain_store::wiki_repo::Recorded;
use serde_json::{json, Value};

use super::claim_json;
use crate::propose::ProposalOutcome;
use crate::view::ClaimView;

#[cfg(test)]
#[path = "proposal_tests.rs"]
mod tests;

fn check_name(check: Check) -> &'static str {
    match check {
        Check::NotRun => "not_run",
        Check::Passed => "passed",
        Check::Failed => "failed",
        Check::NotApplicable => "not_applicable",
        Check::UserReleased => "user_released",
    }
}

pub fn checks_json(checks: &Checks) -> Value {
    json!({
        "source": check_name(checks.source),
        "quote": check_name(checks.quote),
        "validation": check_name(checks.validation),
        "duplicate": check_name(checks.duplicate),
        "frame": check_name(checks.frame),
    })
}

pub fn recorded_json(recorded: &Recorded) -> Value {
    match recorded {
        Recorded::Rejected => json!({ "kind": "rejected" }),
        Recorded::Pending => json!({ "kind": "pending" }),
        Recorded::NewClaim(id) => json!({ "kind": "new_claim", "claim": id.to_string() }),
        Recorded::AttachedSupport { to } => {
            json!({ "kind": "attached_support", "claim": to.to_string() })
        }
        Recorded::ReleasedExisting { to } => {
            json!({ "kind": "released_existing", "claim": to.to_string() })
        }
    }
}

/// The outcome of a proposal with the claim it became or now supports, when there is one.
pub fn proposal_json(outcome: &ProposalOutcome, claim: Option<&ClaimView>) -> Value {
    json!({
        "proposal": outcome.proposal_id.to_string(),
        "stage": outcome.stage.as_str(),
        "checks": checks_json(&outcome.checks),
        "rejection": outcome.rejection,
        "not_integrated": outcome.not_integrated,
        "recorded": recorded_json(&outcome.recorded),
        "quotes": outcome.quotes.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "claim": claim.map(claim_json),
    })
}
