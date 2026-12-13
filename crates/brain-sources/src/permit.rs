//! Per-source permission (FR-028): only sources listed in `Settings.permitted_sources` may be
//! fetched, and the list is empty by default. A source is one locator: after normalisation it
//! must equal a listed entry exactly, so permitting a page does not permit its neighbours or the
//! pages below it. Every fetch of this crate calls [`ensure_permitted`] before any other port.

use std::collections::BTreeSet;

use brain_core::error::PortError;
use brain_core::ids::normalize_locator;
use brain_core::ports::{PermitPort, PortResult};
use brain_core::settings::Settings;

#[cfg(test)]
#[path = "permit_tests.rs"]
mod permit_tests;

/// The project's permitted sources, read from its settings.
#[derive(Debug, Clone, Default)]
pub struct SettingsPermit {
    permitted: BTreeSet<String>,
}

impl SettingsPermit {
    /// Blank entries permit nothing, even when the settings were not validated.
    pub fn new(settings: &Settings) -> Self {
        let permitted = settings
            .permitted_sources
            .iter()
            .map(|locator| normalize_locator(locator))
            .filter(|locator| !locator.is_empty())
            .collect();
        Self { permitted }
    }
}

impl PermitPort for SettingsPermit {
    fn is_permitted(&self, locator: &str) -> PortResult<bool> {
        Ok(self.permitted.contains(&normalize_locator(locator)))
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
