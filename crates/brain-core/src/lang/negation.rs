//! Negation cues of one language (data: `data/vocab/<lang>/negation.toml`).

use serde::Deserialize;

use super::sentences::SentenceRules;
use super::text::{clause_range, find_forms, words};

#[cfg(test)]
#[path = "negation_tests.rs"]
mod negation_tests;

/// A negation cue found in a text. The cue affects `end..scope_end`: the tokens after it, as
/// many as the language data says, but not beyond its clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NegationCue {
    pub start: usize,
    pub end: usize,
    pub scope_end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NegationRules {
    /// How many tokens after a cue the cue is taken to affect.
    pub scope_tokens: usize,
    pub words: Vec<String>,
    pub phrases: Vec<String>,
}

impl NegationRules {
    /// The negation cues of `text`, in order. A phrase wins over the words inside it; a cue's
    /// scope ends with its clause, as the language's `sentences` rules draw it.
    pub fn find(&self, text: &str, sentences: &SentenceRules) -> Vec<NegationCue> {
        let forms: Vec<(String, ())> = self
            .words
            .iter()
            .chain(&self.phrases)
            .map(|form| (form.clone(), ()))
            .collect();
        let text_words = words(text);
        find_forms(text, &forms, sentences)
            .into_iter()
            .map(|hit| {
                let clause_end = clause_range(text, sentences, hit.start).end;
                let scope_end = text_words
                    .iter()
                    .filter(|word| word.start >= hit.end && word.end <= clause_end)
                    .take(self.scope_tokens)
                    .last()
                    .map_or(hit.end, |word| word.end);
                NegationCue {
                    start: hit.start,
                    end: hit.end,
                    scope_end,
                }
            })
            .collect()
    }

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
