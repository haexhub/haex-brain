//! The file behind `--config`: permitted sources and the other [`Settings`], the model endpoint
//! and the data directory. An unknown key anywhere is an error, so a misspelt setting never
//! silently falls back to its default.

use std::path::{Path, PathBuf};

use brain_core::error::ValidationError;
use brain_core::settings::Settings;
use serde::Deserialize;
use thiserror::Error;

#[cfg(test)]
#[path = "config_tests.rs"]
mod config_tests;

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Directory for the database and the `brain/` blobs; `--data` takes precedence.
    pub data_dir: Option<PathBuf>,
    pub model: Option<ModelConfig>,
    pub settings: Settings,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelConfig {
    /// Base URL of an OpenAI-compatible endpoint.
    pub endpoint: String,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid config file: {0}")]
    Parse(String),
    #[error("invalid config: {0}")]
    Invalid(#[from] ValidationError),
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        config.settings.validate()?;
        if let Some(model) = &config.model {
            model.validate()?;
        }
        Ok(config)
    }
}

impl ModelConfig {
    fn validate(&self) -> Result<(), ValidationError> {
        let endpoint = self.endpoint.trim();
        let valid = url::Url::parse(endpoint)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some());
        if valid {
            Ok(())
        } else {
            Err(ValidationError::InvalidValue {
                field: "model.endpoint",
                reason: "must be an HTTP(S) URL with a host".into(),
            })
        }
    }
}
