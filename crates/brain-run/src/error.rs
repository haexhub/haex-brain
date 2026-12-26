//! Errors of the orchestration.

use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_kb::KbError;
use brain_store::StoreError;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum RunError {
    #[error(transparent)]
    Port(#[from] PortError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Knowledge(#[from] KbError),
    /// JSON has no form for it, so the record and the fingerprint could not tell it from others.
    #[error("the temperature {0} is not a finite number")]
    Temperature(f64),
    /// Outputs and proposal are written once, so one of the two was changed since.
    #[error("the recorded output {0} does not give the recorded claim")]
    Diverged(Uuid),
    /// A replay never calls a model, so a request nobody recorded has no answer.
    #[error("the replay holds no unused output for {purpose} with input {fingerprint}")]
    NotRecorded {
        purpose: &'static str,
        fingerprint: BlobId,
    },
}

pub type RunResult<T> = Result<T, RunError>;
