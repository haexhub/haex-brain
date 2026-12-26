//! The port to a language model (contracts/host-ports.md). It is declared here and not in
//! `brain-core`, so that the knowledge base cannot depend on a model (FR-088).

use brain_core::ids::BlobId;
use brain_core::model_identity::ModelIdentity;
use brain_core::ports::PortResult;
use serde::Serialize;

use crate::error::{RunError, RunResult};
use crate::untrusted::Framed;

/// What of a call affects its output, next to the model itself.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ModelSettings {
    pub temperature: f64,
    /// `None` leaves the choice to the model.
    pub seed: Option<u64>,
    pub max_output_tokens: u32,
}

/// One request. The types keep the text of others out of the instructions: those are fixed in
/// the program, and everything else is [`Framed`] (FR-029).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelRequest {
    /// What the output is for, as the record names it.
    pub purpose: &'static str,
    pub instructions: &'static str,
    pub data: Vec<Framed>,
    pub settings: ModelSettings,
}

impl ModelRequest {
    /// The data as the model reads it, apart from the instructions.
    pub fn data_text(&self) -> String {
        let texts: Vec<&str> = self.data.iter().map(Framed::as_str).collect();
        texts.join("\n\n")
    }

    /// The sha256 of the whole request: equal for equal requests, different for any difference.
    pub fn fingerprint(&self) -> RunResult<BlobId> {
        let temperature = self.settings.temperature;
        if !temperature.is_finite() {
            return Err(RunError::Temperature(temperature));
        }
        let request = serde_json::to_vec(self).expect("a request has a JSON form");
        Ok(BlobId::of(&request))
    }
}

/// An output is text and nothing else: it calls no tool and changes nothing by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelAnswer {
    pub text: String,
    /// Of the model that answered, as read from the loaded model.
    pub identity: ModelIdentity,
}

/// One call of a language model. Only [`crate::recording::Recording`] calls it, so that no output
/// is used without a record (FR-043).
pub trait ModelPort {
    /// The host gives `instructions` as the instructions and `data_text` as the user's message.
    fn complete(&self, request: &ModelRequest) -> PortResult<ModelAnswer>;
}
