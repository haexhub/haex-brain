//! Claim type, status and evidence status, and the claim header of the data model.

use serde::{Deserialize, Serialize};

use super::{ClaimClass, ClaimKind, FactRelease};
use crate::error::{ClaimKindError, ValidationError};
use crate::ids::{ClaimId, PageId};
use crate::ports::Timestamp;

#[cfg(test)]
#[path = "types_tests.rs"]
mod types_tests;

/// How a claim is verified and how long it stays fresh (FR-045). The model may propose the
/// type; whether the claim counts as a fact is decided by the checks of that type (FR-058).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimType {
    Definition,
    Formula,
    MeasuredValue,
    Event,
    SoftwareBehaviour,
    Procedure,
    Assessment,
    Opinion,
}

impl ClaimType {
    pub const ALL: [ClaimType; 8] = [
        Self::Definition,
        Self::Formula,
        Self::MeasuredValue,
        Self::Event,
        Self::SoftwareBehaviour,
        Self::Procedure,
        Self::Assessment,
        Self::Opinion,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Definition => "definition",
            Self::Formula => "formula",
            Self::MeasuredValue => "measured_value",
            Self::Event => "event",
            Self::SoftwareBehaviour => "software_behaviour",
            Self::Procedure => "procedure",
            Self::Assessment => "assessment",
            Self::Opinion => "opinion",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ty| ty.as_str() == name)
    }

    /// An assessment or opinion can only be held by someone: it is a position, never a fact.
    pub fn is_position_type(self) -> bool {
        matches!(self, Self::Assessment | Self::Opinion)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimStatus {
    Proposed,
    Integrated,
    Disagreeing,
    Retired,
}

/// Facts only; recomputed by code from supporting sources and disagreements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    SingleSource,
    Corroborated,
    Contested,
    Superseded,
}

/// The header of a claim (data-model `Claim`). Its content lives in revisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub id: ClaimId,
    pub page_id: PageId,
    pub class: ClaimClass,
    pub ty: ClaimType,
    pub kind: ClaimKind,
    pub status: ClaimStatus,
    pub evidence_status: Option<EvidenceStatus>,
    pub fact_release: FactRelease,
    pub frame_independent: bool,
    pub recheck: bool,
    pub valid_from: Option<Timestamp>,
    pub valid_to: Option<Timestamp>,
    pub published_at: Option<Timestamp>,
    pub recorded_at: Option<Timestamp>,
    pub derived: bool,
    /// Its page is in the trash (FR-116). Worked out when the claim is read, never stored with it.
    pub resting: bool,
}

impl Claim {
    /// A proposed claim. Fails when the kind violates the fact rule of FR-058.
    pub fn new(
        id: ClaimId,
        page_id: PageId,
        class: ClaimClass,
        ty: ClaimType,
        kind: ClaimKind,
        fact_release: FactRelease,
    ) -> Result<Self, ClaimKindError> {
        kind.check(class, ty, fact_release)?;
        Ok(Self {
            id,
            page_id,
            class,
            ty,
            kind,
            status: ClaimStatus::Proposed,
            evidence_status: (kind == ClaimKind::Fact).then_some(EvidenceStatus::SingleSource),
            fact_release,
            frame_independent: false,
            recheck: false,
            valid_from: None,
            valid_to: None,
            published_at: None,
            recorded_at: None,
            derived: false,
            resting: false,
        })
    }

    /// Only a fact has an evidence status.
    pub fn set_evidence_status(&mut self, status: EvidenceStatus) -> Result<(), ValidationError> {
        if self.kind != ClaimKind::Fact {
            return Err(ValidationError::InvalidValue {
                field: "evidence_status",
                reason: "only a fact has an evidence status".into(),
            });
        }
        self.evidence_status = Some(status);
        Ok(())
    }

    /// An open disagreement names this claim: a live claim becomes `disagreeing` and a fact
    /// `contested` (FR-015, FR-059).
    pub fn dispute(&mut self) {
        self.restate(ClaimStatus::Disagreeing, EvidenceStatus::Contested);
    }

    /// No open disagreement names this claim, or none any more: it is `integrated` again and a
    /// fact has the status its sources give it, `supported`.
    pub fn settle(&mut self, supported: EvidenceStatus) {
        self.restate(ClaimStatus::Integrated, supported);
    }

    /// Neither proposed nor retired, and its page is not in the trash: part of what the wiki says.
    pub fn is_live(&self) -> bool {
        !self.resting
            && matches!(
                self.status,
                ClaimStatus::Integrated | ClaimStatus::Disagreeing
            )
    }

    /// Only a live claim changes, and a superseded fact stays superseded.
    fn restate(&mut self, status: ClaimStatus, evidence: EvidenceStatus) {
        if !self.is_live() {
            return;
        }
        self.status = status;
        if self.kind == ClaimKind::Fact && self.evidence_status != Some(EvidenceStatus::Superseded)
        {
            self.evidence_status = Some(evidence);
        }
    }
}
