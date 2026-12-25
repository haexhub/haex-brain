//! Conflicts a model suggests (FR-041). Code decides what a suggestion is worth: a conflict the
//! rules prove is confirmed, any other is only possible, and opinions are left alone.

use super::detect::by_rule;
use super::{Certainty, ComparedClaim, Detector, Disagreement, Finding, Reason, Rules};
use crate::claim::ClaimKind;
use crate::ids::ClaimId;
use crate::ports::Timestamp;

/// A suspected conflict, as a model names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub claims: [ClaimId; 2],
    pub explanation: String,
}

impl Candidate {
    pub(super) fn names(&self, a: ClaimId, b: ClaimId) -> bool {
        self.claims == [a, b] || self.claims == [b, a]
    }
}

/// What becomes of a suggestion about `a` and `b`. `None` when it names other claims, when
/// neither side is a fact, or when one is an opinion or assessment, for which no decision is
/// ever asked (FR-054, FR-055).
pub fn settle(
    rules: &Rules<'_>,
    candidate: &Candidate,
    a: &ComparedClaim,
    b: &ComparedClaim,
    at: Timestamp,
) -> Option<Finding> {
    if !candidate.names(a.id, b.id) {
        return None;
    }
    by_rule(rules, a, b, at).or_else(|| {
        let has_fact = a.kind == ClaimKind::Fact || b.kind == ClaimKind::Fact;
        let has_opinion = a.ty.is_position_type() || b.ty.is_position_type();
        (has_fact && !has_opinion).then(|| {
            Finding::Disagreement(Disagreement::open(
                [a.id, b.id],
                Reason::Suggested(candidate.explanation.clone()),
                Certainty::Possible,
                Detector::CandidateModel,
                at,
            ))
        })
    })
}

#[cfg(test)]
#[path = "candidates_tests.rs"]
mod candidates_tests;
