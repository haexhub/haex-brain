//! Errors of the orchestration.

use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_store::StoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RunError {
    #[error(transparent)]
    Port(#[from] PortError),
    #[error(transparent)]
    Store(#[from] StoreError),
    /// A replay never calls a model, so a request nobody recorded has no answer.
    #[error("the replay holds no unused output for {purpose} with input {fingerprint}")]
    NotRecorded {
        purpose: &'static str,
        fingerprint: BlobId,
    },
}

pub type RunResult<T> = Result<T, RunError>;
