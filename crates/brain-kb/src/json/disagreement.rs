//! The JSON views of disagreements and viewpoints (contracts/chat-tools.md, `brain_disagreements`
//! and `brain_viewpoints`), and of what the contradiction check of a proposal found.

use brain_core::conflict::{Decision, Disagreement, Finding, Reason, Status};
use brain_core::ids::ClaimId;
use serde_json::{json, Value};

use super::{claim_json, name, time};
use crate::read::{held_by, DisagreementView, ViewpointOverview};

#[cfg(test)]
#[path = "disagreement_tests.rs"]
mod tests;

fn explanation(reason: &Reason) -> Option<&str> {
    match reason {
        Reason::Suggested(explanation) => Some(explanation),
        Reason::DifferentValues | Reason::OppositeStatements | Reason::Unclear => None,
    }
}

fn decision_json(decision: &Decision) -> Value {
    match decision {
        Decision::Trust(claim) => json!({ "kind": "trust", "claim": claim.to_string() }),
        Decision::HoldBoth => json!({ "kind": "hold_both" }),
        Decision::OwnPosition(text) => json!({ "kind": "own_position", "text": text }),
    }
}

/// A disagreement with the ids of its claims. A `possible` one is not certain (FR-019).
pub fn disagreement_json(disagreement: &Disagreement) -> Value {
    let (status, decision, reason, at) = match &disagreement.status {
        Status::Open => ("open", None, None, None),
        Status::Decided {
            decision,
            reason,
            at,
        } => (
            "decided",
            Some(decision_json(decision)),
            Some(reason),
            Some(at),
        ),
        Status::DismissedAsFalseAlarm { at } => ("dismissed_as_false_alarm", None, None, Some(at)),
    };
    json!({
        "id": disagreement.id.to_string(),
        "claims": disagreement.claims.map(|claim| claim.to_string()),
        "reason": disagreement.reason.as_str(),
        "explanation": explanation(&disagreement.reason),
        "certainty": name(&disagreement.certainty),
        "detector": name(&disagreement.detector),
        "detected_at": time(disagreement.detected_at),
        "status": status,
        "decision": decision,
        "decision_reason": reason,
        "settled_at": at.map(|at| time(*at)),
    })
}

/// An open disagreement on the card of `claim`: which claim says otherwise. The explanation of a
/// model is left out, since it may repeat words of a quote the reader may not see (FR-076).
pub(super) fn open_disagreement_json(disagreement: &Disagreement, claim: ClaimId) -> Value {
    json!({
        "id": disagreement.id.to_string(),
        "other_claim": disagreement.other(claim).to_string(),
        "reason": disagreement.reason.as_str(),
        "certainty": name(&disagreement.certainty),
        "detected_at": time(disagreement.detected_at),
    })
}

/// What the check found: a disagreement, or a claim that differs only by frame, time or scope.
pub fn finding_json(finding: &Finding) -> Value {
    match finding {
        Finding::Disagreement(found) => {
            json!({ "kind": "disagreement", "disagreement": disagreement_json(found) })
        }
        Finding::Scoped(scoped) => json!({
            "kind": "scoped",
            "claims": scoped.claims.map(|claim| claim.to_string()),
            "differs_by": name(&scoped.by),
            "reason": scoped.reason().as_str(),
            "explanation": explanation(scoped.reason()),
        }),
    }
}

/// The open disagreements, each with both claims in full.
pub fn disagreements_json(views: &[DisagreementView]) -> Value {
    let all: Vec<Value> = views
        .iter()
        .map(|view| {
            let mut value = disagreement_json(&view.disagreement);
            value["claims"] = json!(view.claims.each_ref().map(claim_json));
            value
        })
        .collect();
    json!({ "disagreements": all })
}

/// The positions by topic, unranked, each with its holder, date and sources.
pub fn viewpoints_json(question: &str, overviews: &[ViewpointOverview]) -> Value {
    let overviews: Vec<Value> = overviews
        .iter()
        .map(|overview| {
            let positions: Vec<Value> = overview
                .positions
                .iter()
                .map(|view| json!({ "held_by": held_by(view), "claim": claim_json(view) }))
                .collect();
            let own: Vec<Value> = overview
                .own_positions
                .iter()
                .map(|own| {
                    json!({
                        "id": own.id.to_string(),
                        "holder": "user",
                        "text": own.text,
                        "at": time(own.at),
                        "about": own.about.iter().map(ToString::to_string).collect::<Vec<_>>(),
                    })
                })
                .collect();
            json!({
                "page": { "id": overview.page.id.to_string(), "title": overview.page.title },
                "positions": positions,
                "own_positions": own,
            })
        })
        .collect();
    json!({ "question": question, "ranked": false, "viewpoints": overviews })
}
