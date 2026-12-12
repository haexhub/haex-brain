//! Negation cues of one language (data: `data/vocab/<lang>/negation.toml`).

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NegationRules {
    /// How many tokens after a cue the cue is taken to affect.
    pub scope_tokens: usize,
    pub words: Vec<String>,
    pub phrases: Vec<String>,
}

impl NegationRules {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.scope_tokens == 0 {
            return Err("scope_tokens must be at least 1".into());
        }
        if self.words.is_empty() && self.phrases.is_empty() {
            return Err("at least one negation cue is required".into());
        }
        if self
            .words
            .iter()
            .chain(&self.phrases)
            .any(|cue| cue.trim().is_empty())
        {
            return Err("negation cues must not be blank".into());
        }
        Ok(())
    }
}
