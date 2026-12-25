//! Hedging cues of one language (data: `data/vocab/<lang>/hedge.toml`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::sentences::SentenceRules;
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
    /// The cue may also stand after the number it limits (`10 seconds at least`).
    pub trailing: bool,
    /// The cue opens a phrase of its own (`according to Smith, ...`).
    pub opens_phrase: bool,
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
    /// Whether the cue also limits a number that stands before it.
    #[serde(default)]
    pub trailing: bool,
    /// Whether the cue opens a phrase of its own, which hedges the clause next to it although a
    /// comma stands between them (`according to Smith, the mass is 5 kg`).
    #[serde(default)]
    pub opens_phrase: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HedgeRules {
    #[serde(rename = "cue")]
    pub cues: Vec<HedgeCue>,
    /// Phrases that contain a cue word without hedging (`of claims`: a noun, not a verb); the
    /// longer phrase hides the cue inside it.
    #[serde(rename = "neutral", default)]
    pub neutral: Vec<NeutralPhrase>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeutralPhrase {
    pub form: String,
}

impl HedgeRules {
    /// The hedging cues of `text`, in order. A longer cue wins over a shorter one inside it.
    pub fn find(&self, text: &str, sentences: &SentenceRules) -> Vec<HedgeMatch> {
        let forms: Vec<(String, Option<&HedgeCue>)> = self
            .cues
            .iter()
            .map(|cue| (cue.form.clone(), Some(cue)))
            .chain(
                self.neutral
                    .iter()
                    .map(|phrase| (phrase.form.clone(), None)),
            )
            .collect();
        find_forms(text, &forms, sentences)
            .into_iter()
            .filter_map(|hit| {
                let cue = hit.payload?;
                Some(HedgeMatch {
                    start: hit.start,
                    end: hit.end,
                    kind: cue.kind,
                    bound: cue.bound,
                    trailing: cue.trailing,
                    opens_phrase: cue.opens_phrase,
                })
            })
            .collect()
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.cues.is_empty() {
            return Err("at least one hedge cue is required".into());
        }
        let mut seen = BTreeSet::new();
        if self
            .neutral
            .iter()
            .any(|phrase| phrase.form.trim().is_empty())
        {
            return Err("neutral phrases must not be blank".into());
        }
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
            if cue.trailing && cue.kind != HedgeKind::Bound {
                return Err(format!("only a bound cue ({:?}) can be trailing", cue.form));
            }
        }
        Ok(())
    }
}
