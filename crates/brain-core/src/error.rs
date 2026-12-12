//! Typed errors of the knowledge base. Port failures are values of [`PortError`]: a call that
//! fails returns no data at all, so no caller can build a partial claim from it.

use thiserror::Error;

use crate::claim::ClaimType;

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
    Port(#[from] PortError),
    #[error(transparent)]
    Lang(#[from] LangError),
}

pub type Result<T> = std::result::Result<T, BrainError>;
