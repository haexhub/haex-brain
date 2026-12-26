//! A scripted language model for tests.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use brain_core::error::PortError;
use brain_core::model_identity::ModelIdentity;
use brain_core::ports::PortResult;

use crate::ports::{ModelAnswer, ModelPort, ModelRequest};

#[derive(Debug, Default)]
struct Script {
    answers: VecDeque<String>,
    requests: Vec<ModelRequest>,
}

/// Gives its answers in the order they were set and keeps every request, including the ones it
/// cannot answer.
#[derive(Debug)]
pub struct ScriptedModel {
    identity: ModelIdentity,
    script: Mutex<Script>,
}

impl ScriptedModel {
    pub fn new(identity: ModelIdentity) -> Self {
        Self {
            identity,
            script: Mutex::default(),
        }
    }

    pub fn respond(&self, text: &str) {
        self.script().answers.push_back(text.to_owned());
    }

    pub fn requests(&self) -> Vec<ModelRequest> {
        self.script().requests.clone()
    }

    fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ModelPort for ScriptedModel {
    fn complete(&self, request: &ModelRequest) -> PortResult<ModelAnswer> {
        let mut script = self.script();
        script.requests.push(request.clone());
        let text = script
            .answers
            .pop_front()
            .ok_or_else(|| PortError::NotFound {
                port: "ModelPort",
                what: format!("an answer for {}", request.purpose),
            })?;
        Ok(ModelAnswer {
            text,
            identity: self.identity.clone(),
        })
    }
}
