//! Controlled vocabulary of one language (data: `data/vocab/<lang>/terms.toml`). A term has a
//! language-neutral id, shared by every language, and the surface forms it takes in this one.

use std::collections::BTreeSet;

use serde::Deserialize;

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
