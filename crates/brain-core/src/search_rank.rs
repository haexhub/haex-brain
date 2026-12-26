//! The order of search results (FR-042): the same candidates always come out in the same order,
//! whatever order they arrive in. No model takes part.
//!
//! Order: relevance (higher first), then credibility, then fresh before expired, then claim id.
//! The sides of a disagreement are kept together at the place of the best-ranked side, so a
//! reader never sees one side without the other (the caller lists every side as a candidate). A
//! claim in several disagreements keeps the sides of all of them together. The positions on one
//! topic are kept together the same way.

use std::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::credibility::Level;
use crate::ids::ClaimId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub claim: ClaimId,
    /// Whole-number score from the text search; higher is more relevant.
    pub relevance: u32,
    pub credibility: Level,
    pub expired: bool,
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

/// The claim ids in result order. `disputes` names pairs of claims that are
/// shown together, such as the two of a disagreement.
pub fn rank(candidates: &[Candidate], disputes: &[[ClaimId; 2]]) -> Vec<ClaimId> {
    let mut sorted = candidates.to_vec();
    sorted.sort_by_key(Candidate::key);
    // A claim listed more than once counts with its best entry.
    let mut listed = BTreeSet::new();
    sorted.retain(|candidate| listed.insert(candidate.claim));

    let mut sides: BTreeMap<ClaimId, Vec<ClaimId>> = BTreeMap::new();
    for [a, b] in disputes {
        sides.entry(*a).or_default().push(*b);
        sides.entry(*b).or_default().push(*a);
    }
    // Every claim takes the place of the best one it is connected to by disagreements.
    let mut places: BTreeMap<ClaimId, usize> = BTreeMap::new();
    for (place, candidate) in sorted.iter().enumerate() {
        let mut connected = vec![candidate.claim];
        while let Some(claim) = connected.pop() {
            if let Entry::Vacant(entry) = places.entry(claim) {
                entry.insert(place);
                connected.extend(sides.get(&claim).into_iter().flatten());
            }
        }
    }
    sorted.sort_by_key(|candidate| places[&candidate.claim]);
    sorted.iter().map(|candidate| candidate.claim).collect()
}

#[cfg(test)]
#[path = "search_rank_tests.rs"]
mod search_rank_tests;
