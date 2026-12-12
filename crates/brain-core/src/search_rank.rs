//! The order of search results (FR-042): the same candidates always come out in the same order,
//! whatever order they arrive in. No model takes part.
//!
//! Order: relevance (higher first), then credibility, then fresh before expired, then claim id.
//! The sides of one disagreement are kept together at the place of the best-ranked side, so a
//! reader never sees one side without the other (the caller lists every side as a candidate).

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::credibility::Level;
use crate::ids::{ClaimId, DisagreementId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub claim: ClaimId,
    /// Whole-number score from the text search; higher is more relevant.
    pub relevance: u32,
    pub credibility: Level,
    pub expired: bool,
    pub disagreement: Option<DisagreementId>,
}

impl Candidate {
    fn key(&self) -> (Reverse<u32>, Reverse<Level>, bool, ClaimId) {
        (
            Reverse(self.relevance),
            Reverse(self.credibility),
            self.expired,
            self.claim,
        )
    }
}

/// The claim ids in result order.
pub fn rank(candidates: &[Candidate]) -> Vec<ClaimId> {
    // A claim listed more than once counts with its best entry.
    let mut best: BTreeMap<ClaimId, Candidate> = BTreeMap::new();
    for candidate in candidates {
        best.entry(candidate.claim)
            .and_modify(|entry| {
                let disagreement = match (entry.disagreement, candidate.disagreement) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (Some(a), None) | (None, Some(a)) => Some(a),
                    (None, None) => None,
                };
                if candidate.key() < entry.key() {
                    *entry = *candidate;
                }
                entry.disagreement = disagreement;
            })
            .or_insert(*candidate);
    }
    let mut sorted: Vec<Candidate> = best.into_values().collect();
    sorted.sort_by_key(|c| c.key());

    // Where each disagreement first appears is where all of its sides are placed.
    let mut sides: BTreeMap<DisagreementId, Vec<ClaimId>> = BTreeMap::new();
    for candidate in &sorted {
        if let Some(dispute) = candidate.disagreement {
            sides.entry(dispute).or_default().push(candidate.claim);
        }
    }
    let mut result = Vec::with_capacity(sorted.len());
    for candidate in sorted {
        match candidate.disagreement {
            None => result.push(candidate.claim),
            Some(dispute) => {
                if let Some(group) = sides.remove(&dispute) {
                    result.extend(group);
                }
            }
        }
    }
    result
}

#[cfg(test)]
#[path = "search_rank_tests.rs"]
mod search_rank_tests;
