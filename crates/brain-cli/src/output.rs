//! What a command prints: plain text by default, JSON with `--json`, and its exit code.

use serde_json::{json, Value};

use crate::error::CliError;

pub struct Report {
    pub text: String,
    pub json: Value,
    /// `0`, or `1` when the command ran but a check failed (a rejected proposal, a quote that is
    /// not verified).
    pub code: u8,
}

impl Report {
    pub fn ok(text: String, json: Value) -> Self {
        Self {
            text,
            json,
            code: 0,
        }
    }

    /// The output for stdout.
    pub fn render(&self, as_json: bool) -> String {
        if as_json {
            pretty(&self.json)
        } else {
            self.text.clone()
        }
    }
}

/// The output of a failure: the message for stderr, or a JSON object for stdout with `--json`.
pub fn render_error(error: &CliError, as_json: bool) -> String {
    if as_json {
        pretty(&json!({ "error": error.message, "exit_code": error.code }))
    } else {
        format!("error: {}", error.message)
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}
