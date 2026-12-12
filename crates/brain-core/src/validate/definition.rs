//! Definitions and mathematical statements: the defined term and its definition must stand
//! together in the quote, and the definition must be what the quote says (FR-039).

use super::expr;
use super::failure::{Part, ValidationFailure};
use super::support::{
    check_conditions, clause_region, mentions, parts, sentence_region, within, Anchors,
};
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{Atom, ClaimType, StructuredValue, Value};

#[cfg(test)]
#[path = "definition_tests.rs"]
mod definition_tests;

pub struct Definition;

impl Validator for Definition {
    fn claim_type(&self) -> ClaimType {
        ClaimType::Definition
    }

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>> {
        let found = parts(view, claim)?;
        let definition = match &claim.value {
            Value::Text(text) => mentions(view, &Atom::Surface(text.clone()), Part::Value),
            Value::Term(id) => mentions(view, &Atom::Term(id.clone()), Part::Value),
            Value::Expression(expression) => match expr::find(&view.text, expression) {
                Some(found) => Ok(found),
                None => Err(ValidationFailure::EmptyPhrase(Part::Value)),
            },
            _ => {
                return Err(vec![ValidationFailure::WrongShape {
                    ty: ClaimType::Definition,
                    expected: "a text, a term or an expression",
                }])
            }
        }
        .map_err(|f| vec![f])?;
        if definition.is_empty() {
            return Err(vec![ValidationFailure::Unsupported {
                part: Part::Value,
                what: super::formula::value_text(&claim.value),
            }]);
        }
        let bound = definition.iter().find_map(|value| {
            let sentence = view.sentence_of(value.start);
            let own_text = !matches!(claim.value, Value::Expression(_));
            let subject: Vec<_> = within(&found.subject, &sentence)
                .into_iter()
                .filter(|s| !own_text || s.end <= value.start || s.start >= value.end)
                .collect();
            (!subject.is_empty()).then(|| (value.clone(), subject))
        });
        let Some((value, subject)) = bound else {
            return Err(vec![ValidationFailure::NotBound {
                part: Part::Subject,
                what: super::support::describe(&claim.subject),
                reason: "the definition is not in the sentence of the term",
            }]);
        };
        let mut spans = subject;
        spans.push(value.clone());
        let property = found
            .property
            .as_deref()
            .map(|p| within(p, &sentence_region(view, &spans)))
            .unwrap_or_default();
        spans.extend(property);
        let sentence = sentence_region(view, &spans);
        let mut carried = check_conditions(view, claim, &sentence, std::slice::from_ref(&value))?;
        carried.push(value.clone());
        Ok(Checked {
            anchors: vec![Anchors {
                region: clause_region(view, &spans),
                spans,
                carried,
                numeric_value: None,
            }],
            flags: Vec::new(),
        })
    }
}
