//! Reading what a model answered. A field nobody asked for makes the whole answer unusable, so that
//! nothing of it is taken for more than it is (FR-029).

use brain_core::claim::StructuredValue;
use brain_kb::json::structured_value;
use brain_kb::KbError;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;

#[cfg(test)]
#[path = "answers_tests.rs"]
mod tests;

/// The longest explanation that is kept, in characters.
const EXPLANATION_LIMIT: usize = 500;

/// An answer that does not have the form that was asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unusable;

impl From<serde_json::Error> for Unusable {
    fn from(_: serde_json::Error) -> Self {
        Self
    }
}

impl From<KbError> for Unusable {
    fn from(_: KbError) -> Self {
        Self
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Conflicts {
    conflicts: Vec<Value>,
}

/// A conflict as a model named it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conflict {
    /// The number of the claim in the question, from 1.
    pub number: usize,
    pub explanation: String,
}

/// The structure of the claim; `None` when the model says it has none. A holder is not the
/// model's to name.
pub(crate) fn structure(output: &str) -> Result<Option<StructuredValue>, Unusable> {
    let answer: Value = serde_json::from_str(unfenced(output))?;
    if answer.is_null() {
        return Ok(None);
    }
    if !answer.is_object() {
        return Err(Unusable);
    }
    let value = structured_value(&answer)?;
    if value.position.is_some() {
        return Err(Unusable);
    }
    Ok(Some(value))
}

pub(crate) fn conflicts(output: &str) -> Result<Vec<Conflict>, Unusable> {
    let answer: Conflicts = object(serde_json::from_str(unfenced(output))?)?;
    let shortened = answer.conflicts.into_iter().map(|conflict| {
        let conflict: Conflict = object(conflict)?;
        let explanation = conflict.explanation.trim();
        Ok(Conflict {
            explanation: explanation.chars().take(EXPLANATION_LIMIT).collect(),
            ..conflict
        })
    });
    shortened.collect()
}

/// `serde` would also take a list of the values without their names.
fn object<T: DeserializeOwned>(value: Value) -> Result<T, Unusable> {
    if !value.is_object() {
        return Err(Unusable);
    }
    Ok(serde_json::from_value(value)?)
}

/// The answer without the code fence many models put around JSON.
fn unfenced(output: &str) -> &str {
    let output = output.trim();
    output
        .strip_prefix("```")
        .and_then(|rest| rest.strip_suffix("```"))
        .map_or(output, |inner| {
            inner.strip_prefix("json").unwrap_or(inner).trim()
        })
}
