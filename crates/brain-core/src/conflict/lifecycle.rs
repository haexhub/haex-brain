//! A disagreement from its detection to the user's decision (FR-015 to FR-018). Settling one
//! never touches the claims or their sources, and only the user does it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{Certainty, Difference, Reason};
use crate::actor::Actor;
use crate::error::ConflictError;
use crate::ids::{ClaimId, DisagreementId};
use crate::ports::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detector {
    StructuredRule,
    CandidateModel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Trust(ClaimId),
    HoldBoth,
    /// The user's own words, stored as the user's position next to the claims.
    OwnPosition(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Open,
    Decided {
        decision: Decision,
        reason: String,
        at: Timestamp,
    },
    DismissedAsFalseAlarm {
        at: Timestamp,
    },
}

/// Two factual claims that contradict each other, or possibly do. A third claim that contradicts
/// both makes two further disagreements, so that each pair is decided on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disagreement {
    pub id: DisagreementId,
    /// The smaller id first.
    pub claims: [ClaimId; 2],
    pub reason: Reason,
    pub certainty: Certainty,
    pub detector: Detector,
    pub detected_at: Timestamp,
    pub status: Status,
}

impl Disagreement {
    /// The claim that disagrees with `claim`, one of the two.
    pub fn other(&self, claim: ClaimId) -> ClaimId {
        let [a, b] = self.claims;
        if claim == a {
            b
        } else {
            a
        }
    }

    pub(super) fn open(
        mut claims: [ClaimId; 2],
        reason: Reason,
        certainty: Certainty,
        detector: Detector,
        detected_at: Timestamp,
    ) -> Self {
        claims.sort();
        Self {
            id: DisagreementId::between(claims[0], claims[1]),
            claims,
            reason,
            certainty,
            detector,
            detected_at,
            status: Status::Open,
        }
    }

    /// When a settlement by `by` at `at` counts. A correction comes after what it corrects, also
    /// when the clock of its device is behind, or the earlier one would still hold.
    fn settlement_time(&self, by: &Actor, at: Timestamp) -> Result<Timestamp, ConflictError> {
        check_user(by)?;
        Ok(match self.status {
            Status::Open => at,
            Status::Decided { at: before, .. } | Status::DismissedAsFalseAlarm { at: before } => at
                .max(Timestamp::from_unix_seconds(
                    before.unix_seconds().saturating_add(1),
                )),
        })
    }

    /// Stores the user's decision with its reason and date, also in place of an earlier one (FR-017).
    pub fn decide(
        &mut self,
        by: &Actor,
        decision: Decision,
        reason: &str,
        at: Timestamp,
    ) -> Result<(), ConflictError> {
        let at = self.settlement_time(by, at)?;
        if reason.trim().is_empty() {
            return Err(ConflictError::MissingReason);
        }
        match &decision {
            Decision::Trust(claim) if !self.claims.contains(claim) => {
                return Err(ConflictError::ClaimNotInvolved(*claim))
            }
            Decision::OwnPosition(text) if text.trim().is_empty() => {
                return Err(ConflictError::EmptyPosition)
            }
            _ => {}
        }
        self.status = Status::Decided {
            decision,
            reason: reason.to_owned(),
            at,
        };
        Ok(())
    }

    /// The user says that the claims do not contradict each other.
    pub fn dismiss(&mut self, by: &Actor, at: Timestamp) -> Result<(), ConflictError> {
        let at = self.settlement_time(by, at)?;
        self.status = Status::DismissedAsFalseAlarm { at };
        Ok(())
    }
}

fn check_user(by: &Actor) -> Result<(), ConflictError> {
    if by.may_decide() {
        Ok(())
    } else {
        Err(ConflictError::NotPermitted)
    }
}

/// The open disagreements that involve one of the `touched` claims, oldest first. Every answer,
/// run and listing shows them until the user settles them (FR-016).
pub fn unresolved_touching<'a>(
    disagreements: &'a [Disagreement],
    touched: &BTreeSet<ClaimId>,
) -> Vec<&'a Disagreement> {
    let mut open: Vec<_> = disagreements
        .iter()
        .filter(|d| d.status == Status::Open && d.claims.iter().any(|c| touched.contains(c)))
        .collect();
    open.sort_by_key(|d| (d.detected_at, d.id));
    open
}

/// Two claims with different values that differ in frame, period or scope: proposed as scoped
/// claims instead of a disagreement (FR-018).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedProposal {
    pub claims: [ClaimId; 2],
    pub by: Difference,
    reason: Reason,
    certainty: Certainty,
    detector: Detector,
}

impl ScopedProposal {
    pub fn reason(&self) -> &Reason {
        &self.reason
    }

    pub(super) fn new(
        mut claims: [ClaimId; 2],
        by: Difference,
        reason: Reason,
        certainty: Certainty,
        detector: Detector,
    ) -> Self {
        claims.sort();
        Self {
            claims,
            by,
            reason,
            certainty,
            detector,
        }
    }

    /// The user says that the claims contradict each other all the same.
    pub fn overrule(self, by: &Actor, at: Timestamp) -> Result<Disagreement, ConflictError> {
        check_user(by)?;
        Ok(Disagreement::open(
            self.claims,
            self.reason,
            self.certainty,
            self.detector,
            at,
        ))
    }
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod lifecycle_tests;
