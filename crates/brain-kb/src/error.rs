//! Errors of the facade. A check that fails is not an error: a rejected proposal is an outcome
//! with its reason. Errors are refusals, missing records and failures of the store or a port.

use brain_core::error::{LangError, QuoteError};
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
    #[error("{0}")]
    Invalid(String),
}

impl From<rusqlite::Error> for KbError {
    fn from(error: rusqlite::Error) -> Self {
        KbError::Store(StoreError::Sql(error))
    }
}

pub type KbResult<T> = Result<T, KbError>;
