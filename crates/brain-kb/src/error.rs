//! Errors of the facade. A check that fails is not an error: a rejected proposal is an outcome
//! with its reason. Errors are refusals, missing records and failures of the store or a port.

use brain_core::error::{LangError, QuoteError};
use brain_core::page_text::PageTextError;
use brain_sources::archive::SourcesError;
use brain_store::StoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum KbError {
    /// The caller's level does not allow the operation (contracts/knowledge-access.md).
    #[error("{actor} may not {operation}")]
    NotAllowed {
        actor: &'static str,
        operation: &'static str,
    },
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Sources(#[from] SourcesError),
    #[error(transparent)]
    Lang(#[from] LangError),
    #[error(transparent)]
    Quote(#[from] QuoteError),
    /// A text that cannot be a page version: raw HTML, too long or a nested property (FR-108).
    #[error(transparent)]
    PageText(#[from] PageTextError),
    /// A source with the fetched locator was added under another id while it was fetched,
    /// perhaps by another device; nothing was recorded, and running the operation again fetches
    /// for the source stored now (research R17).
    #[error("source {locator} changed while it was fetched; run it again")]
    ChangedWhileFetching { locator: String },
    #[error("{0}")]
    Invalid(String),
}

pub type KbResult<T> = Result<T, KbError>;
