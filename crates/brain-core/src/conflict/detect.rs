//! Checks a new claim against the claims of the wiki before it is integrated (FR-014), and counts
//! how often the check was wrong (SC-017).

use super::candidates::{settle, Candidate};
use super::{
    compare, ComparedClaim, Comparison, Detector, Disagreement, Finding, Rules, ScopedProposal,
    Status,
};
use crate::ports::Timestamp;

/// What the rules alone find between two claims.
pub(super) fn by_rule(
    rules: &Rules<'_>,
    a: &ComparedClaim,
    b: &ComparedClaim,
    at: Timestamp,
) -> Option<Finding> {
    match compare(rules, a, b) {
        Comparison::Unrelated | Comparison::Compatible => None,
        Comparison::Scoped {
            by,
            reason,
            certainty,
        } => Some(Finding::Scoped(ScopedProposal::new(
            [a.id, b.id],
            by,
            reason,
            certainty,
            Detector::StructuredRule,
        ))),
        Comparison::Contradiction { reason, certainty } => {
            Some(Finding::Disagreement(Disagreement::open(
                [a.id, b.id],
                reason,
                certainty,
                Detector::StructuredRule,
                at,
            )))
        }
    }
}

/// Every disagreement and scoped-claim proposal between `new` and the `existing` claims, in the
/// order of the existing claims' ids.
pub fn detect(
    rules: &Rules<'_>,
    new: &ComparedClaim,
    existing: &[ComparedClaim],
    candidates: &[Candidate],
    at: Timestamp,
) -> Vec<Finding> {
    let mut others: Vec<_> = existing.iter().filter(|other| other.id != new.id).collect();
    others.sort_by_key(|other| other.id);
    others
        .into_iter()
        .filter_map(
            |other| match candidates.iter().find(|c| c.names(new.id, other.id)) {
                Some(candidate) => settle(rules, candidate, new, other, at),
                None => by_rule(rules, new, other, at),
            },
        )
        .collect()
}

/// How many of `disagreements` the user dismissed as false alarms, per 100 of the `new_claims`
/// whose check raised them. Confirmed ones count too, which is stricter than SC-017 asks. `None`
/// without new claims.
pub fn false_alarms_per_hundred(disagreements: &[Disagreement], new_claims: u32) -> Option<f64> {
    let dismissed = disagreements
        .iter()
        .filter(|d| matches!(d.status, Status::DismissedAsFalseAlarm { .. }))
        .count();
    (new_claims > 0).then(|| dismissed as f64 * 100.0 / f64::from(new_claims))
}

#[cfg(test)]
#[path = "detect_tests.rs"]
mod detect_tests;
