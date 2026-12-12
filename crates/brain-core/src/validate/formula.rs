//! Formulas: the expression must be the quoted one after normalisation, and the quote must
//! carry it for the subject and scope the claim names (FR-039).

use super::expr;
use super::failure::{Part, ValidationFailure};
use super::support::{check_conditions, clause_region, parts, within, Anchors};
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
        let mut selected = None;
        let mut condition_failures = None;
        for value in &places {
            let clause = view.clause_of(value.start);
            // The subject may be a symbol of the formula itself, as `T` in `T = 2π √(l/g)`.
            let subject = within(&found.subject, &clause);
            if subject.is_empty() {
                continue;
            }
            let property = found.property.as_deref().map(|p| within(p, &clause));
            if property.as_ref().is_some_and(Vec::is_empty) {
                continue;
            }
            let mut spans = subject.clone();
            if let Some(property) = &property {
                spans.extend(property.iter().cloned());
            }
            spans.push(value.clone());
            let clause = clause_region(view, &spans);
            let carried = match check_conditions(view, claim, &clause, std::slice::from_ref(value))
            {
                Ok(carried) => carried,
                Err(failures) => {
                    condition_failures = Some(failures);
                    continue;
                }
            };
            selected = Some((value.clone(), spans, carried));
            break;
        }
        let Some((value, spans, mut carried)) = selected else {
            if let Some(failures) = condition_failures {
                return Err(failures);
            }
            let failure = if places.is_empty() {
                ValidationFailure::Unsupported {
                    part: Part::Value,
                    what: expression.clone(),
                }
            } else {
                ValidationFailure::NotBound {
                    part: Part::Subject,
                    what: super::support::describe(&claim.subject),
                    reason: "the formula and its conditions are not bound to the subject",
                }
            };
            return Err(vec![failure]);
        };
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
