//! Hedging cues of one language (data: `data/vocab/<lang>/hedge.toml`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::text::find_forms;

#[cfg(test)]
#[path = "hedge_tests.rs"]
mod hedge_tests;

/// A hedging cue found in a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HedgeMatch {
    pub start: usize,
    pub end: usize,
    pub kind: HedgeKind,
    pub bound: Option<BoundRelation>,
}

/// Comparator expressed by a numeric bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundRelation {
    LessThan,
    AtMost,
    GreaterThan,
    AtLeast,
}

/// What a hedge does to the statement it stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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
    /// A limit, not a value: `below`, `at least`.
    Bound,
}

impl HedgeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Epistemic => "epistemic",
            Self::Reported => "reported",
            Self::Approximation => "approximation",
            Self::Generality => "generality",
            Self::Bound => "bound",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HedgeCue {
    pub form: String,
    pub kind: HedgeKind,
    #[serde(default)]
    pub bound: Option<BoundRelation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HedgeRules {
    #[serde(rename = "cue")]
    pub cues: Vec<HedgeCue>,
}

impl HedgeRules {
    /// The hedging cues of `text`, in order. A longer cue wins over a shorter one inside it.
    pub fn find(&self, text: &str) -> Vec<HedgeMatch> {
        let forms: Vec<(String, (HedgeKind, Option<BoundRelation>))> = self
            .cues
            .iter()
            .map(|cue| (cue.form.clone(), (cue.kind, cue.bound)))
            .collect();
        find_forms(text, &forms)
            .into_iter()
            .map(|hit| HedgeMatch {
                start: hit.start,
                end: hit.end,
                kind: hit.payload.0,
                bound: hit.payload.1,
            })
            .collect()
    }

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
            if (cue.kind == HedgeKind::Bound) != cue.bound.is_some() {
                return Err(format!("bound cue {:?} needs a comparator", cue.form));
            }
        }
        Ok(())
    }
}
