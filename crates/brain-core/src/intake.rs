//! Intake: the stages a proposed claim passes before it is part of a wiki (FR-003 to FR-005,
//! FR-014, FR-047, FR-058, FR-068). `proposed -> checked -> integrated`, or `rejected` with a
//! reason.
//!
//! The checks run in a fixed order, source, quote, type validation, duplicate, frame, and the
//! first failure rejects. Last, a new claim is compared with the claims of the wiki: a
//! contradiction never rejects it, both claims stay and are marked as disagreeing (FR-015).
//! Everything is decided by code; no model is called, and the outcome does not depend on who
//! proposed (only a release as a fact, and integration, are limited to some actors). A proposal reaches `checked` only through the checks.

mod checks;
mod types;

use std::collections::BTreeSet;

use crate::actor::Actor;
use crate::claim::{Claim, ClaimKind, ClaimStatus, ClaimType, FactRelease, Position};
use crate::conflict::Finding;
use crate::error::{IntakeError, QuoteError};
use crate::ids::{ClaimId, QuoteId, SourceExtractionId, SourceVersionId};
use crate::ports::Timestamp;
use crate::quote::VerifiedQuote;
use crate::validate::{ValidationFailure, ValidationFlag};

pub use types::{
    Content, Context, Draft, ExistingClaim, FrameBasis, FrameLink, QuoteDraft, SourceMaterial,
    SourceOrigin,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Proposed,
    Checked,
    Integrated,
    Rejected,
}

impl Stage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Stage::Proposed => "proposed",
            Stage::Checked => "checked",
            Stage::Integrated => "integrated",
            Stage::Rejected => "rejected",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [
            Self::Proposed,
            Self::Checked,
            Self::Integrated,
            Self::Rejected,
        ]
        .into_iter()
        .find(|stage| stage.as_str() == name)
    }
}

/// How far one check got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Check {
    #[default]
    NotRun,
    Passed,
    Failed,
    /// Free text: nothing to check mechanically.
    NotApplicable,
    /// The check failed or is unavailable and the user released the claim as a fact.
    UserReleased,
    /// The check found something for the user to look at; this rejects nothing.
    Raised,
}

impl Check {
    pub fn as_str(self) -> &'static str {
        match self {
            Check::NotRun => "not_run",
            Check::Passed => "passed",
            Check::Failed => "failed",
            Check::NotApplicable => "not_applicable",
            Check::UserReleased => "user_released",
            Check::Raised => "raised",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Checks {
    pub source: Check,
    pub quote: Check,
    pub validation: Check,
    pub duplicate: Check,
    pub frame: Check,
    /// Only for a new claim that is structured or that a model suggested a conflict for: code
    /// cannot compare free text, and a repeat of an existing claim adds no statement.
    pub contradiction: Check,
    /// Quote-verification results retained even when a later check rejects the proposal.
    pub verified_quotes: Vec<AcceptedQuote>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckName {
    Source,
    Quote,
    TypeValidation,
    Frame,
}

/// Why a proposal was rejected, typed so that callers can act on it.
#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    Intake(IntakeError),
    Quote {
        index: usize,
        error: QuoteError,
    },
    /// The failures of each quote, in the order the quotes were proposed.
    Validation {
        failures: Vec<Vec<ValidationFailure>>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rejection {
    pub check: CheckName,
    pub reason: Reason,
}

impl Rejection {
    /// The reason as a sentence for the person who proposed.
    pub fn describe(&self) -> String {
        match &self.reason {
            Reason::Intake(error) => error.to_string(),
            Reason::Quote { index, error } => format!("quote {}: {error}", index + 1),
            Reason::Validation { failures } => failures
                .iter()
                .enumerate()
                .flat_map(|(index, list)| {
                    list.iter()
                        .map(move |failure| format!("quote {}: {failure}", index + 1))
                })
                .collect::<Vec<_>>()
                .join("; "),
        }
    }
}

/// A quote that was found in its source version, with the id derived from where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedQuote {
    pub id: QuoteId,
    pub source_version: SourceVersionId,
    pub source_extraction: SourceExtractionId,
    pub language: String,
    pub verified: VerifiedQuote,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Disposition {
    NewClaim(Box<Claim>),
    /// The claim repeats an existing one; the new quotes become additional support (FR-004).
    AttachSupport {
        to: ClaimId,
    },
    /// A duplicate was explicitly released by the user and its existing claim must be promoted.
    ReleaseExisting {
        to: ClaimId,
    },
}

/// What a proposal that passed the checks would add.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub disposition: Disposition,
    pub quotes: Vec<AcceptedQuote>,
    pub flags: Vec<ValidationFlag>,
    /// The failed checks over which the user released the claim as a fact; they stay on record.
    pub released_over: Vec<Vec<ValidationFailure>>,
    /// The disagreements with claims of the wiki, and the claims it differs from only by frame,
    /// time or scope (FR-014, FR-018).
    pub findings: Vec<Finding>,
}

impl Checked {
    fn disagrees(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| matches!(finding, Finding::Disagreement(_)))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    draft: Draft,
    stage: Stage,
    checks: Checks,
    rejection: Option<Rejection>,
    checked: Option<Checked>,
}

/// A proposal that has been through the checks.
pub fn intake(ctx: &Context<'_>, draft: Draft) -> Proposal {
    let mut proposal = Proposal::new(draft);
    proposal
        .run_checks(ctx)
        .expect("a new proposal is in stage proposed");
    proposal
}

impl Proposal {
    pub fn new(mut draft: Draft) -> Self {
        drop_repeats(&mut draft);
        Self {
            draft,
            stage: Stage::Proposed,
            checks: Checks::default(),
            rejection: None,
            checked: None,
        }
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    pub fn checks(&self) -> &Checks {
        &self.checks
    }

    /// Set exactly when the stage is `rejected`.
    pub fn rejection(&self) -> Option<&Rejection> {
        self.rejection.as_ref()
    }

    /// Set from `checked` on.
    pub fn checked(&self) -> Option<&Checked> {
        self.checked.as_ref()
    }

    fn transition_error(&self, to: Stage) -> IntakeError {
        IntakeError::InvalidTransition {
            from: self.stage.as_str(),
            to: to.as_str(),
        }
    }

    /// `proposed -> checked` when every check passes, `proposed -> rejected` at the first that
    /// fails. Only available in stage `proposed`.
    pub fn run_checks(&mut self, ctx: &Context<'_>) -> Result<Stage, IntakeError> {
        if self.stage != Stage::Proposed {
            return Err(self.transition_error(Stage::Checked));
        }
        match evaluate(ctx, &self.draft, &mut self.checks) {
            Ok(checked) => {
                self.checked = Some(checked);
                self.stage = Stage::Checked;
            }
            Err(rejection) => {
                self.rejection = Some(rejection);
                self.stage = Stage::Rejected;
            }
        }
        Ok(self.stage)
    }

    /// `checked -> integrated`. The user and the assistant may integrate; another agent never
    /// does (FR-090). A new claim becomes `integrated`, or `disagreeing` when it contradicts an
    /// existing one, and is recorded at `at`.
    pub fn integrate(&mut self, by: &Actor, at: Timestamp) -> Result<&Checked, IntakeError> {
        if self.stage != Stage::Checked {
            return Err(self.transition_error(Stage::Integrated));
        }
        if matches!(by, Actor::Agent { .. }) {
            return Err(IntakeError::IntegrationNotPermitted);
        }
        if matches!(&self.draft.content, Content::FreeText(_))
            && self
                .checked
                .as_ref()
                .is_some_and(|checked| matches!(checked.disposition, Disposition::NewClaim(ref claim) if claim.kind == ClaimKind::Position))
        {
            check_attribution(self.draft.ty, self.draft.free_text_position())?;
        }
        let checked = self
            .checked
            .as_mut()
            .expect("a checked proposal has results");
        let disagrees = checked.disagrees();
        if let Disposition::NewClaim(claim) = &mut checked.disposition {
            claim.status = ClaimStatus::Integrated;
            if disagrees {
                claim.dispute();
            }
            claim.recorded_at = Some(at);
        }
        self.stage = Stage::Integrated;
        Ok(&*checked)
    }
}

/// What a free-text position of type `ty` must say about who holds it: the holder (FR-054) and
/// for an assessment also the date it was given (FR-060).
pub fn check_attribution(ty: ClaimType, position: Option<&Position>) -> Result<(), IntakeError> {
    let position = position
        .filter(|position| !position.holder.trim().is_empty())
        .ok_or(IntakeError::MissingPositionHolder)?;
    if ty == ClaimType::Assessment && position.given_on.is_none() {
        return Err(IntakeError::MissingPositionDate);
    }
    Ok(())
}

/// A frame or an origin named twice counts once, as the store keeps one row for it. Where the
/// two disagree on how the frame is known, the weaker basis holds.
fn drop_repeats(draft: &mut Draft) {
    let mut frames: Vec<FrameLink> = Vec::with_capacity(draft.frames.len());
    for link in draft.frames.drain(..) {
        match frames.iter_mut().find(|kept| kept.frame == link.frame) {
            Some(kept) if kept.basis != link.basis => kept.basis = FrameBasis::Inferred,
            Some(_) => {}
            None => frames.push(link),
        }
    }
    draft.frames = frames;
    let mut seen = BTreeSet::new();
    draft.derived_from.retain(|claim| seen.insert(*claim));
}

/// Runs the checks in order, recording how far each got; the first failure ends the run.
fn evaluate(ctx: &Context<'_>, draft: &Draft, checks: &mut Checks) -> Result<Checked, Rejection> {
    let sources = step(checks::source(ctx, draft), &mut checks.source)?;
    let verified = step(checks::quotes(ctx, draft, &sources), &mut checks.quote)?;
    checks.verified_quotes = checks::accept(draft, verified.clone(), None);
    let validation = step(
        checks::type_validation(ctx, draft, &verified),
        &mut checks.validation,
    )?;
    let (kind, release, flags, keep, released_over) = match validation {
        checks::Validation::Passed {
            kind,
            flags,
            supporting,
        } => (kind, FactRelease::None, flags, Some(supporting), Vec::new()),
        checks::Validation::Unchecked { release, failed } => {
            let kind =
                ClaimKind::determine(draft.content.class(), draft.ty, release).map_err(|e| {
                    checks.validation = Check::Failed;
                    checks::kind_rejection(e)
                })?;
            checks.validation = match release {
                FactRelease::UserReleased => Check::UserReleased,
                FactRelease::None => Check::NotApplicable,
            };
            (kind, release, Vec::new(), None, failed)
        }
    };
    let existing = checks::duplicate(ctx, draft);
    checks.duplicate = Check::Passed;
    step(checks::frame(draft), &mut checks.frame)?;
    let disposition = match existing {
        Some(to) if release == FactRelease::UserReleased => Disposition::ReleaseExisting { to },
        Some(to) => Disposition::AttachSupport { to },
        None => checks::new_claim(draft, kind, release)?,
    };
    let findings = match &disposition {
        Disposition::NewClaim(claim) => checks::contradictions(ctx, draft, claim),
        Disposition::AttachSupport { .. } | Disposition::ReleaseExisting { .. } => None,
    };
    checks.contradiction = match &findings {
        None => Check::NotApplicable,
        Some(found) if found.is_empty() => Check::Passed,
        Some(_) => Check::Raised,
    };
    Ok(Checked {
        disposition,
        quotes: checks::accept(draft, verified, keep.as_deref()),
        flags,
        released_over,
        findings: findings.unwrap_or_default(),
    })
}

/// Records a check as passed or failed and hands its result on.
fn step<T>(result: Result<T, Rejection>, slot: &mut Check) -> Result<T, Rejection> {
    *slot = if result.is_ok() {
        Check::Passed
    } else {
        Check::Failed
    };
    result
}

#[cfg(test)]
mod contradiction_tests;
#[cfg(test)]
mod duplicate_frame_tests;
#[cfg(test)]
mod extraction_tests;
#[cfg(test)]
#[path = "intake_tests.rs"]
mod intake_tests;
#[cfg(test)]
mod position_release_tests;
#[cfg(test)]
mod release_tests;
#[cfg(test)]
mod test_helpers_tests;
