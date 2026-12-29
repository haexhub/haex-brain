//! Per-source permission (FR-028): only sources listed in `Settings.permitted_sources` may be
//! fetched, and the list is empty by default. An entry is one locator or, with wildcards, an
//! address pattern ([`AddressPattern`], FR-113). Every fetch of this crate calls
//! [`ensure_permitted`] before any other port.

use brain_core::error::PortError;
use brain_core::ports::{PermitPort, PortResult};
use brain_core::settings::Settings;

use crate::pattern::AddressPattern;

#[cfg(test)]
#[path = "permit_tests.rs"]
mod permit_tests;

/// The project's permitted sources, read from its settings.
#[derive(Debug, Clone, Default)]
pub struct SettingsPermit {
    permitted: Vec<AddressPattern>,
}

impl SettingsPermit {
    /// Blank and malformed entries permit nothing, even when the settings were not validated.
    pub fn new(settings: &Settings) -> Self {
        let permitted = settings
            .permitted_sources
            .iter()
            .filter_map(|entry| AddressPattern::parse(entry).ok())
            .collect();
        Self { permitted }
    }
}

impl PermitPort for SettingsPermit {
    fn is_permitted(&self, locator: &str) -> PortResult<bool> {
        Ok(self.permitted.iter().any(|entry| entry.matches(locator)))
    }
}

/// Fails with [`PortError::NotPermitted`] unless the source is permitted. A failing permit port
/// is passed on as a refusal, never read as permission.
pub fn ensure_permitted(permit: &dyn PermitPort, locator: &str) -> PortResult<()> {
    if permit.is_permitted(locator)? {
        Ok(())
    } else {
        Err(PortError::NotPermitted {
            locator: locator.to_owned(),
        })
    }
}
