//! Identity of the model behind a record (FR-083). Adapter fields stay empty until a later
//! milestone brings tuned weights.

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;
use crate::ids::{derive_id, ModelIdentityId};

#[cfg(test)]
#[path = "model_identity_tests.rs"]
mod model_identity_tests;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelIdentity {
    pub name: String,
    pub version: String,
    pub adapter_name: String,
    pub adapter_version: String,
    pub weights_fingerprint: String,
    pub settings_hash: String,
}

impl ModelIdentity {
    pub fn new(
        name: &str,
        version: &str,
        weights_fingerprint: &str,
        settings_hash: &str,
    ) -> Result<Self, ValidationError> {
        require("name", name)?;
        require("version", version)?;
        Ok(Self {
            name: name.to_owned(),
            version: version.to_owned(),
            adapter_name: String::new(),
            adapter_version: String::new(),
            weights_fingerprint: weights_fingerprint.to_owned(),
            settings_hash: settings_hash.to_owned(),
        })
    }

    /// The same identity with tuned weights; name and version of the adapter are both required.
    pub fn with_adapter(mut self, name: &str, version: &str) -> Result<Self, ValidationError> {
        require("adapter_name", name)?;
        require("adapter_version", version)?;
        self.adapter_name = name.to_owned();
        self.adapter_version = version.to_owned();
        Ok(self)
    }

    pub fn has_adapter(&self) -> bool {
        !self.adapter_name.is_empty()
    }

    /// Derived from every field: equal identities share an id, any difference gives another.
    pub fn id(&self) -> ModelIdentityId {
        ModelIdentityId::from_uuid(derive_id(
            "model-identity",
            &[
                self.name.as_bytes(),
                self.version.as_bytes(),
                self.adapter_name.as_bytes(),
                self.adapter_version.as_bytes(),
                self.weights_fingerprint.as_bytes(),
                self.settings_hash.as_bytes(),
            ],
        ))
    }
}

fn require(field: &'static str, value: &str) -> Result<(), ValidationError> {
    if value.trim().is_empty() {
        Err(ValidationError::EmptyField(field))
    } else {
        Ok(())
    }
}
