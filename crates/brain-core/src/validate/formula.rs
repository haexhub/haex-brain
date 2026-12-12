//! Formulas: the expression must be the quoted one after normalisation, and the quote must
//! carry it for the subject and scope the claim names (FR-039).

use super::expr;
use super::failure::{Part, ValidationFailure};
use super::support::{check_conditions, clause_region, parts, sentence_region, within, Anchors};
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{ClaimType, StructuredValue, Value};

#[cfg(test)]
#[path = "formula_tests.rs"]
mod formula_tests;

pub struct Formula;

pub(super) fn value_text(value: &Value) -> String {
    match value {
        Value::Text(text) | Value::Expression(text) | Value::Term(text) => text.clone(),
        other => format!("{other:?}"),
    }
}

impl Validator for Formula {
    fn claim_type(&self) -> ClaimType {
        ClaimType::Formula
    }

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>> {
        let found = parts(view, claim)?;
        let Value::Expression(expression) = &claim.value else {
            return Err(vec![ValidationFailure::WrongShape {
                ty: ClaimType::Formula,
                expected: "an expression",
            }]);
        };
        let Some(places) = expr::find(&view.text, expression) else {
            return Err(vec![ValidationFailure::EmptyPhrase(Part::Value)]);
        };
        let bound = places.iter().find_map(|value| {
            let sentence = view.sentence_of(value.start);
            // The subject may be a symbol of the formula itself, as `T` in `T = 2π √(l/g)`.
            let subject = within(&found.subject, &sentence);
            (!subject.is_empty()).then(|| (value.clone(), subject))
        });
        let Some((value, subject)) = bound else {
            let failure = if places.is_empty() {
                ValidationFailure::Unsupported {
                    part: Part::Value,
                    what: expression.clone(),
                }
            } else {
                ValidationFailure::NotBound {
                    part: Part::Subject,
                    what: super::support::describe(&claim.subject),
                    reason: "the formula is not in the sentence of the subject",
                }
            };
            return Err(vec![failure]);
        };
        let mut spans = subject;
        spans.push(value.clone());
        let sentence = sentence_region(view, &spans);
        let mut carried = check_conditions(view, claim, &sentence, std::slice::from_ref(&value))?;
        carried.push(value);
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
