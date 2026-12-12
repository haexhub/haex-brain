//! Settings of the knowledge base, with defaults and validation. A pure type: reading it from a
//! file or from the host's storage is the host's job.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;

#[cfg(test)]
#[path = "settings_tests.rs"]
mod settings_tests;

/// Claim types of the data model; keys of [`Settings::freshness`] must be one of these.
const CLAIM_TYPES: [&str; 8] = [
    "definition",
    "formula",
    "measured_value",
    "event",
    "software_behaviour",
    "procedure",
    "assessment",
    "opinion",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Sources the project allows to fetch from (FR-028). Empty means nothing is permitted.
    pub permitted_sources: Vec<String>,
    /// How often a rejected proposal may be revised before intake gives up.
    pub max_revision_attempts: u32,
    /// A location report is fresh while `checked_at` is younger than this (FR-093).
    pub archive_report_max_age_days: u32,
    /// Validity in days per claim type, replacing the freshness policy (FR-045).
    pub freshness: BTreeMap<String, u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            permitted_sources: Vec::new(),
            max_revision_attempts: 3,
            archive_report_max_age_days: 30,
            freshness: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.max_revision_attempts == 0 {
            return Err(invalid("max_revision_attempts", "must be at least 1"));
        }
        if self.archive_report_max_age_days == 0 {
            return Err(invalid("archive_report_max_age_days", "must be at least 1"));
        }
        if self.permitted_sources.iter().any(|s| s.trim().is_empty()) {
            return Err(invalid("permitted_sources", "entries must not be blank"));
        }
        for (claim_type, days) in &self.freshness {
            if !CLAIM_TYPES.contains(&claim_type.as_str()) {
                return Err(invalid(
                    "freshness",
                    &format!("unknown claim type {claim_type}"),
                ));
            }
            if *days == 0 {
                return Err(invalid(
                    "freshness",
                    &format!("{claim_type} must be at least 1 day"),
                ));
            }
        }
        Ok(())
    }
}

fn invalid(field: &'static str, reason: &str) -> ValidationError {
    ValidationError::InvalidValue {
        field,
        reason: reason.to_owned(),
    }
}
