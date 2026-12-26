//! Contradictions between claims: found by code, disclosed, and settled only by the user (FR-014
//! to FR-019, FR-041). A model may suggest a conflict; it never confirms or settles one.
//!
//! Positions of the opinion kind are never compared here: differing opinions are legitimate and
//! are shown side by side instead (FR-054, FR-055).

mod candidates;
mod detect;
mod lifecycle;
mod structured;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::claim::{ClaimKind, ClaimType, StructuredValue};
use crate::ids::{ClaimId, PageId};
use crate::lang::UnitTable;
use crate::ports::Timestamp;

pub use candidates::{settle, Candidate};
pub use detect::{detect, detect_unknown, false_alarms_per_hundred};
pub use lifecycle::{
    unresolved_touching, Decision, Detector, Disagreement, ScopedProposal, Status,
};
pub use structured::compare;

/// A claim reduced to what decides whether it contradicts another.
#[derive(Debug, Clone, PartialEq)]
pub struct ComparedClaim {
    pub id: ClaimId,
    pub ty: ClaimType,
    pub kind: ClaimKind,
    /// `None` for free text, which code cannot compare.
    pub value: Option<StructuredValue>,
    /// Empty for a frame-independent claim, which holds in every frame.
    pub frames: BTreeSet<PageId>,
    pub valid_from: Option<Timestamp>,
    pub valid_to: Option<Timestamp>,
}

/// What a comparison needs besides the two claims.
#[derive(Debug, Clone, Copy)]
pub struct Rules<'a> {
    pub units: &'a UnitTable,
    /// The frames a user confirmed. Any other frame counts as the same as every frame, so that a
    /// wrongly assigned one cannot hide a contradiction (FR-070).
    pub confirmed_frames: &'a BTreeSet<PageId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    DifferentValues,
    /// One claim denies what the other states.
    OppositeStatements,
    /// The values differ in a way code cannot judge, such as two wordings.
    Unclear,
    /// A model suggested the conflict.
    Suggested {
        /// In the model's words; empty once they were permanently removed (FR-061), and for a
        /// reader who may not see them (FR-076).
        explanation: String,
        /// The record of the model's output. `None` only for one stored before records existed.
        record: Option<Uuid>,
    },
}

impl Reason {
    /// The name without the explanation of a suggestion.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DifferentValues => "different_values",
            Self::OppositeStatements => "opposite_statements",
            Self::Unclear => "unclear",
            Self::Suggested { .. } => "suggested",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    Confirmed,
    /// Shown to the user as a possible disagreement (FR-019, FR-041).
    Possible,
}

/// What keeps two claims with different values apart (FR-018).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difference {
    /// Different confirmed frames, definitions included.
    Frame,
    Time,
    Scope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comparison {
    /// The claims do not answer the same question, or code cannot tell.
    Unrelated,
    Compatible,
    /// They would contradict each other if they did not differ in `by`.
    Scoped {
        by: Difference,
        reason: Reason,
        certainty: Certainty,
    },
    Contradiction {
        reason: Reason,
        certainty: Certainty,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    Disagreement(Disagreement),
    Scoped(ScopedProposal),
}

#[cfg(test)]
mod test_helpers_tests;
