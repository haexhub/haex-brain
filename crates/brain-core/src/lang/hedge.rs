//! Hedging cues of one language (data: `data/vocab/<lang>/hedge.toml`).

use std::collections::BTreeSet;

use serde::Deserialize;

/// What a hedge does to the statement it stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HedgeKind {
    /// Possible or probable, not certain.
    Epistemic,
    /// Passed on without being vouched for.
    Reported,
    /// Not exact.
    Approximation,
    /// Not always true.
    Generality,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HedgeCue {
    pub form: String,
    pub kind: HedgeKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HedgeRules {
    #[serde(rename = "cue")]
    pub cues: Vec<HedgeCue>,
}

impl HedgeRules {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.cues.is_empty() {
            return Err("at least one hedge cue is required".into());
        }
        let mut seen = BTreeSet::new();
        for cue in &self.cues {
            if cue.form.trim().is_empty() {
                return Err("hedge cues must not be blank".into());
            }
            if !seen.insert(cue.form.as_str()) {
                return Err(format!("hedge cue {:?} appears twice", cue.form));
            }
        }
        Ok(())
    }
}
