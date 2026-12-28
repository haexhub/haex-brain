//! The JSON views of disagreements and viewpoints (contracts/chat-tools.md, `brain_disagreements`
//! and `brain_viewpoints`), and of what the contradiction check of a proposal found.

use brain_core::conflict::{Decision, Disagreement, Finding, Reason, Status};
use serde_json::{json, Value};

use super::{claim_json, name, time};
use crate::read::{held_by, DisagreementView, ViewpointOverview};
use crate::view::OpenDisagreement;

#[cfg(test)]
#[path = "disagreement_tests.rs"]
mod tests;

/// `None` also when the model's words were removed or left out for the reader.
fn explanation(reason: &Reason) -> Option<&str> {
    match reason {
        Reason::Suggested { explanation, .. } => {
            Some(explanation.as_str()).filter(|e| !e.is_empty())
        }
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

/// The fields of a disagreement that say how it was settled.
fn settlement_json(status: &Status) -> Value {
    let (status_name, decision, reason, at) = match status {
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
        "status": status_name,
        "decision": decision,
        "decision_reason": reason,
        "settled_at": at.map(|at| time(*at)),
    })
}

fn merge(into: &mut Value, fields: Value) {
    if let (Value::Object(into), Value::Object(fields)) = (into, fields) {
        into.extend(fields);
    }
}

/// A disagreement with the ids of its claims. A `possible` one is not certain (FR-019).
pub fn disagreement_json(disagreement: &Disagreement) -> Value {
    let mut value = json!({
        "id": disagreement.id.to_string(),
        "claims": disagreement.claims.map(|claim| claim.to_string()),
        "reason": disagreement.reason.as_str(),
        "explanation": explanation(&disagreement.reason),
        "certainty": name(&disagreement.certainty),
        "detector": name(&disagreement.detector),
        "detected_at": time(disagreement.detected_at),
    });
    merge(&mut value, settlement_json(&disagreement.status));
    value
}

/// An open disagreement on the card of a claim: which claim says otherwise.
pub(super) fn open_disagreement_json(open: &OpenDisagreement) -> Value {
    json!({
        "id": open.id.to_string(),
        "other_claim": open.other.to_string(),
        "reason": open.reason,
        "certainty": name(&open.certainty),
        "detected_at": time(open.detected_at),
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

/// Disagreements, each with both claims in full and the settlements a later one replaced.
pub fn disagreements_json(views: &[DisagreementView]) -> Value {
    let all: Vec<Value> = views
        .iter()
        .map(|view| {
            let mut value = disagreement_json(&view.disagreement);
            value["claims"] = json!(view.claims.each_ref().map(claim_json));
            if !view.replaced.is_empty() {
                value["replaced"] = view.replaced.iter().map(settlement_json).collect();
            }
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
