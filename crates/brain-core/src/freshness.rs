//! How long a claim stays fresh (FR-045, FR-049). The default validity per claim type is data
//! (`data/freshness/policy.toml`); the settings can replace it per type.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::claim::ClaimType;
use crate::error::ValidationError;
use crate::ports::Timestamp;
use crate::settings::Settings;

const POLICY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/freshness/policy.toml"
));

const SECONDS_PER_DAY: i64 = 86_400;

#[derive(Debug, Deserialize)]
struct PolicyFile {
    validity_days: BTreeMap<ClaimType, u32>,
}

/// Default validity in days per claim type; a type without an entry does not expire by age.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreshnessPolicy {
    days: BTreeMap<ClaimType, u32>,
}

/// What freshness is judged from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Basis {
    pub ty: ClaimType,
    /// An explicit end of validity; when set it decides, whatever the age.
    pub valid_to: Option<Timestamp>,
    /// The later of the time the claim was recorded and the last time it was revalidated.
    pub confirmed_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// Fresh up to and including `until`; `None` means it does not expire.
    Fresh {
        until: Option<Timestamp>,
    },
    Expired {
        since: Timestamp,
    },
}

impl Freshness {
    pub fn is_expired(&self) -> bool {
        matches!(self, Freshness::Expired { .. })
    }
}

fn invalid(reason: impl Into<String>) -> ValidationError {
    ValidationError::InvalidValue {
        field: "freshness policy",
        reason: reason.into(),
    }
}

impl FreshnessPolicy {
    pub fn builtin() -> Result<Self, ValidationError> {
        Self::from_toml(POLICY)
    }

    pub fn from_toml(text: &str) -> Result<Self, ValidationError> {
        let file: PolicyFile = toml::from_str(text).map_err(|e| invalid(e.to_string()))?;
        for ty in ClaimType::ALL {
            let days = file.validity_days.get(&ty);
            let never_expires = matches!(ty, ClaimType::Definition | ClaimType::Formula);
            match (never_expires, days) {
                (true, Some(_)) => {
                    return Err(invalid(format!("{} does not expire by age", ty.as_str())))
                }
                (false, None) => return Err(invalid(format!("{} needs a default", ty.as_str()))),
                (false, Some(0)) => {
                    return Err(invalid(format!("{} must be at least 1 day", ty.as_str())))
                }
                _ => {}
            }
        }
        Ok(Self {
            days: file.validity_days,
        })
    }

    /// Validity in days: the setting for the type, else the default, else none.
    pub fn validity_days(&self, ty: ClaimType, settings: &Settings) -> Option<u32> {
        settings
            .freshness
            .get(&ty)
            .or_else(|| self.days.get(&ty))
            .copied()
    }

    /// Whether the claim is fresh at `now`. An explicit `valid_to` decides when present.
    pub fn assess(&self, settings: &Settings, basis: &Basis, now: Timestamp) -> Freshness {
        let until = basis.valid_to.or_else(|| {
            self.validity_days(basis.ty, settings).map(|days| {
                Timestamp::from_unix_seconds(
                    basis
                        .confirmed_at
                        .unix_seconds()
                        .saturating_add(i64::from(days) * SECONDS_PER_DAY),
                )
            })
        });
        match until {
            Some(end) if now > end => Freshness::Expired { since: end },
            other => Freshness::Fresh { until: other },
        }
    }
}

#[cfg(test)]
#[path = "freshness_tests.rs"]
mod freshness_tests;
