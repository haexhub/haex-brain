//! Errors of the repositories.

use brain_core::error::{ClaimKindError, PortError, ValidationError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    /// An error of haex-crdt's read view, or of a plain connection.
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    /// An error of haex-crdt's write path or of its transactions.
    #[error(transparent)]
    Crdt(#[from] haex_crdt::Error),
    #[error("{operation}; savepoint rollback also failed: {rollback}")]
    AtomicWriteRollback {
        operation: Box<StoreError>,
        rollback: rusqlite::Error,
    },
    #[error("{what} {id} not found")]
    NotFound { what: &'static str, id: String },
    /// Content that was permanently removed (FR-061); it is shown as "removed", never as missing.
    #[error("{what} {id} was removed")]
    Removed { what: &'static str, id: String },
    #[error("invalid {field}: {reason}")]
    Invalid { field: &'static str, reason: String },
    /// A stored value that the types of `brain-core` cannot read back.
    #[error("stored {field} is not readable: {reason}")]
    Corrupt { field: &'static str, reason: String },
    #[error("only the owner may remove content permanently")]
    NotOwner,
    #[error(transparent)]
    Port(#[from] PortError),
    #[error(transparent)]
    Validation(#[from] ValidationError),
    #[error(transparent)]
    ClaimKind(#[from] ClaimKindError),
}

pub type StoreResult<T> = Result<T, StoreError>;

pub(crate) fn invalid(field: &'static str, reason: impl Into<String>) -> StoreError {
    StoreError::Invalid {
        field,
        reason: reason.into(),
    }
}

pub(crate) fn not_found(what: &'static str, id: impl ToString) -> StoreError {
    StoreError::NotFound {
        what,
        id: id.to_string(),
    }
}
