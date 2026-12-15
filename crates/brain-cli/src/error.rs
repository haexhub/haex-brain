//! Failures of a command and their exit codes (contracts/cli.md): `1` a check or validation
//! failed, `2` a usage error, `3` a permission or port failure.

use brain_kb::KbError;
use brain_sources::archive::SourcesError;
use brain_store::migrate::MigrateError;
use brain_store::StoreError;

use crate::config::ConfigError;
use crate::device::DeviceError;

#[cfg(test)]
#[path = "error_tests.rs"]
mod error_tests;

pub const FAILED: u8 = 1;
pub const USAGE: u8 = 2;
pub const PORT: u8 = 3;

#[derive(Debug)]
pub struct CliError {
    pub code: u8,
    pub message: String,
}

pub type CliResult<T> = Result<T, CliError>;

impl CliError {
    pub fn failed(message: impl Into<String>) -> Self {
        Self::new(FAILED, message)
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(USAGE, message)
    }

    pub fn port(message: impl Into<String>) -> Self {
        Self::new(PORT, message)
    }

    fn new(code: u8, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

fn store_code(error: &StoreError) -> u8 {
    match error {
        StoreError::NotFound { .. }
        | StoreError::Removed { .. }
        | StoreError::Invalid { .. }
        | StoreError::Validation(_)
        | StoreError::ClaimKind(_) => FAILED,
        // The database is the storage port of the tool; a refusal of the owner action is a
        // permission failure.
        StoreError::Port(_)
        | StoreError::Sql(_)
        | StoreError::AtomicWriteRollback { .. }
        | StoreError::Corrupt { .. }
        | StoreError::NotOwner => PORT,
    }
}

fn sources_code(error: &SourcesError) -> u8 {
    match error {
        SourcesError::Port(_) => PORT,
        _ => FAILED,
    }
}

impl From<KbError> for CliError {
    fn from(error: KbError) -> Self {
        let code = match &error {
            KbError::NotAllowed { .. } => PORT,
            KbError::Store(error) => store_code(error),
            KbError::Sources(error) => sources_code(error),
            KbError::Lang(_) | KbError::Quote(_) | KbError::Invalid(_) => FAILED,
        };
        Self::new(code, error.to_string())
    }
}

impl From<StoreError> for CliError {
    fn from(error: StoreError) -> Self {
        Self::new(store_code(&error), error.to_string())
    }
}

impl From<ConfigError> for CliError {
    fn from(error: ConfigError) -> Self {
        Self::usage(error.to_string())
    }
}

impl From<DeviceError> for CliError {
    fn from(error: DeviceError) -> Self {
        Self::port(error.to_string())
    }
}

impl From<MigrateError> for CliError {
    fn from(error: MigrateError) -> Self {
        Self::port(format!("cannot prepare the database: {error}"))
    }
}

impl From<rusqlite::Error> for CliError {
    fn from(error: rusqlite::Error) -> Self {
        Self::port(format!("database: {error}"))
    }
}
