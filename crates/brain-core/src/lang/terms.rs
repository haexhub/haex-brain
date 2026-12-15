//! Controlled vocabulary of one language (data: `data/vocab/<lang>/terms.toml`). A term has a
//! language-neutral id, shared by every language, and the surface forms it takes in this one.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::sentences::SentenceRules;
use super::text::find_forms;

#[cfg(test)]
#[path = "terms_tests.rs"]
mod terms_tests;

/// A controlled term found in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermMatch {
    pub id: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Term {
    pub id: String,
    /// The expert whose wiki uses the term, such as `physics`.
    pub domain: String,
    pub forms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TermTable {
    #[serde(rename = "term")]
    pub terms: Vec<Term>,
}

impl TermTable {
    pub fn find(&self, id: &str) -> Option<&Term> {
        self.terms.iter().find(|term| term.id == id)
    }

    /// The term that has exactly this surface form.
    pub fn find_by_form(&self, form: &str) -> Option<&Term> {
        self.terms
            .iter()
            .find(|term| term.forms.iter().any(|f| f == form))
    }

    /// The terms whose surface forms occur in `text`, as whole words in any letter case. A longer
    /// form (`kinetic energy`) hides the shorter one inside it (`energy`).
    pub fn find_in(&self, text: &str, sentences: &SentenceRules) -> Vec<TermMatch> {
        let forms: Vec<(String, usize)> = self
            .terms
            .iter()
            .enumerate()
            .flat_map(|(index, term)| term.forms.iter().map(move |form| (form.clone(), index)))
            .collect();
        find_forms(text, &forms, sentences)
            .into_iter()
            .map(|hit| TermMatch {
                id: self.terms[hit.payload].id.clone(),
                start: hit.start,
                end: hit.end,
            })
            .collect()
    }

    /// Whether `text` uses a surface form of the term with this id.
    pub fn contains(&self, id: &str, text: &str, sentences: &SentenceRules) -> bool {
        self.find_in(text, sentences).iter().any(|hit| hit.id == id)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        let mut forms = BTreeSet::new();
        for term in &self.terms {
            if term.id.trim().is_empty() || term.domain.trim().is_empty() {
                return Err("a term needs an id and a domain".into());
            }
            if !ids.insert(term.id.as_str()) {
                return Err(format!("term id {:?} appears twice", term.id));
            }
            if term.forms.is_empty() {
                return Err(format!("term {:?} has no surface form", term.id));
            }
            for form in &term.forms {
                if form.trim().is_empty() {
                    return Err(format!("term {:?} has a blank surface form", term.id));
                }
                if !forms.insert(form.as_str()) {
                    return Err(format!("surface form {form:?} belongs to two terms"));
                }
            }
        }
        Ok(())
    }
}
