//! Every use of a language model goes through here (FR-043, FR-083, research R9): a live call is
//! stored with the model's identity, its settings and the fingerprint of its input before anyone
//! sees the output, and a replay serves stored outputs without a model.

use std::sync::{Mutex, PoisonError};

use brain_core::actor::Actor;
use brain_core::ports::ClockPort;
use brain_store::db::Transactions;
use brain_store::model_repo::{add_model_record, ModelRecord};
use uuid::Uuid;

use crate::error::{RunError, RunResult};
use crate::ports::{ModelPort, ModelRequest};

#[cfg(test)]
#[path = "recording_tests.rs"]
mod tests;

/// A model as the rest of this crate sees it: its outputs come with their record.
pub trait RecordedModel {
    fn complete(&self, request: &ModelRequest) -> RunResult<ModelRecord>;
}

/// Calls the model and stores what it answers.
pub struct Recording<'a, D> {
    pub model: &'a dyn ModelPort,
    pub db: &'a D,
    pub clock: &'a dyn ClockPort,
    /// For whom the model is called.
    pub actor: &'a Actor,
}

impl<D: Transactions> RecordedModel for Recording<'_, D> {
    /// An output that could not be stored is an error and not returned.
    fn complete(&self, request: &ModelRequest) -> RunResult<ModelRecord> {
        let input_fingerprint = request.fingerprint()?;
        let answer = self.model.complete(request)?;
        let record = ModelRecord {
            id: Uuid::new_v4(),
            actor: self.actor.clone(),
            purpose: request.purpose.to_owned(),
            identity: answer.identity,
            settings: serde_json::to_value(request.settings).expect("settings have a JSON form"),
            input_fingerprint,
            made_from: request
                .data
                .iter()
                .flat_map(|data| data.made_from().iter().copied())
                .collect(),
            output: answer.text,
            at: self.clock.now(),
        };
        self.db.write(|tx| add_model_record(tx, &record))?;
        Ok(record)
    }
}

/// Serves the records of an earlier run. It has no model, so it cannot make a live call.
/// It holds the outputs it was given: read the records for each replay, since a permanent removal
/// does not reach the ones already read.
#[derive(Debug)]
pub struct Replay(Mutex<Vec<ModelRecord>>);

impl Replay {
    /// `records` in the order the outputs were given.
    pub fn new(records: Vec<ModelRecord>) -> Self {
        Self(Mutex::new(records))
    }
}

impl RecordedModel for Replay {
    /// The first unused output for exactly this request: a model may answer the same request
    /// differently each time.
    fn complete(&self, request: &ModelRequest) -> RunResult<ModelRecord> {
        let fingerprint = request.fingerprint()?;
        let mut records = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match records
            .iter()
            .position(|record| record.input_fingerprint == fingerprint)
        {
            Some(index) => Ok(records.remove(index)),
            None => Err(RunError::NotRecorded {
                purpose: request.purpose,
                fingerprint,
            }),
        }
    }
}
