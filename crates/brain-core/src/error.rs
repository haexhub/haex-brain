//! Typed errors of the knowledge base. Port failures are values of [`PortError`]: a call that
//! fails returns no data at all, so no caller can build a partial claim from it.

use thiserror::Error;

use crate::claim::ClaimType;
use crate::ids::ClaimId;

#[cfg(test)]
#[path = "error_tests.rs"]
mod error_tests;

/// A value or structure that does not meet its rules.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ValidationError {
    #[error("{0} must not be empty")]
    EmptyField(&'static str),
    #[error("invalid {field}: {reason}")]
    InvalidValue { field: &'static str, reason: String },
}

/// A claim kind that the data model forbids (FR-058).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ClaimKindError {
    #[error("a fact must be a structured claim or released by the user")]
    FactNeedsStructureOrRelease,
    #[error("a claim of type {0:?} is a position and never a fact")]
    PositionTypeAsFact(ClaimType),
}

/// A quote that cannot be accepted.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum QuoteError {
    #[error("quote not found in the source text")]
    NotFound,
    #[error("quote is empty")]
    Empty,
    #[error("quote is in language {found}, the source is in {expected}")]
    WrongLanguage { expected: String, found: String },
    #[error("the span does not lie on the normalized text of the source")]
    InvalidSpan,
}

/// A proposal that intake refuses or cannot move forward.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IntakeError {
    #[error("claim has no quote linked to a source version")]
    MissingQuote,
    #[error("claim references no frame and is not declared frame-independent")]
    MissingFrame,
    #[error("the source originates from the assistant's own output")]
    AssistantOutputAsSource,
    #[error("stage change from {from} to {to} is not allowed")]
    InvalidTransition {
        from: &'static str,
        to: &'static str,
    },
    #[error("a quote refers to a source version that is not known")]
    UnknownSourceVersion,
    #[error("a derived claim must list the claims it was derived from")]
    DerivationMissing,
    #[error("claims are listed as the origin of a claim that is not marked as derived")]
    DerivationNotMarked,
    #[error("claim declares itself frame-independent and also references a frame")]
    ConflictingFrameDeclaration,
    #[error("only the user may release a claim as a fact")]
    ReleaseNotPermitted,
    #[error("the claim has no content")]
    EmptyContent,
    #[error("a free-text position needs a holder")]
    MissingPositionHolder,
    #[error("a free-text assessment needs a date")]
    MissingPositionDate,
    #[error("only the user or the assistant may integrate a checked proposal")]
    IntegrationNotPermitted,
    #[error(transparent)]
    ClaimKind(ClaimKindError),
}

/// A disagreement that cannot be settled as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ConflictError {
    #[error("only the user settles a disagreement")]
    NotPermitted,
    #[error("the disagreement is already settled")]
    AlreadySettled,
    #[error("claim {0} is not part of the disagreement")]
    ClaimNotInvolved(ClaimId),
    #[error("a decision needs a reason")]
    MissingReason,
    #[error("the user's own position has no text")]
    EmptyPosition,
}

/// A failed call across a host port.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PortError {
    #[error("{port} failed: {detail}")]
    Failed { port: &'static str, detail: String },
    #[error("{port}: {what} not found")]
    NotFound { port: &'static str, what: String },
    #[error("source not permitted: {locator}")]
    NotPermitted { locator: String },
}

/// Language data that is missing, unreadable or inconsistent.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LangError {
    #[error("unknown language: {0}")]
    UnknownLanguage(String),
    #[error("language {language} has no data file {file}")]
    MissingFile {
        language: String,
        file: &'static str,
    },
    #[error("cannot read {file}: {message}")]
    Parse { file: String, message: String },
    #[error("invalid {file}: {reason}")]
    Invalid { file: String, reason: String },
}

/// Every failure of `brain-core`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BrainError {
    #[error(transparent)]
    Validation(#[from] ValidationError),
    #[error(transparent)]
    ClaimKind(#[from] ClaimKindError),
    #[error(transparent)]
    Quote(#[from] QuoteError),
    #[error(transparent)]
    Intake(#[from] IntakeError),
    #[error(transparent)]
    Conflict(#[from] ConflictError),
    #[error(transparent)]
    Port(#[from] PortError),
    #[error(transparent)]
    Lang(#[from] LangError),
}

pub type Result<T> = std::result::Result<T, BrainError>;
