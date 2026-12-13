//! Definitions and mathematical statements: the defined term and its definition must stand
//! together in the quote, and the definition must be what the quote says (FR-039).

use super::expr;
use super::failure::{Part, ValidationFailure};
use super::support::{check_conditions, clause_region, mentions, parts, within, Anchors};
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
        let mut selected = None;
        let mut condition_failures = None;
        for value in &definition {
            // Attribution and definitions often put the subject in a neighbouring clause of
            // the same sentence: “Hobby-Erfinder behauptet, eine Maschine …”.
            let clause = view.sentence_of(value.start);
            let own_text = !matches!(claim.value, Value::Expression(_));
            // Another clause only introduces the subject when the value starts its own clause;
            // a lead-in such as “, and Beta is” belongs to another subject.
            let value_clause = view.clause_of(value.start);
            let starts_clause = view.text[value_clause.start..value.start]
                .chars()
                .all(|c| !c.is_alphanumeric())
                || view.text[value_clause.start..value.start]
                    .split_whitespace()
                    .next()
                    .is_some_and(|word| {
                        matches!(
                            word.to_ascii_lowercase().as_str(),
                            "is" | "are" | "was" | "were" | "ist" | "sind" | "war" | "waren"
                        )
                    });
            let subject: Vec<_> = within(&found.subject, &clause)
                .into_iter()
                .filter(|s| !own_text || s.end <= value.start || s.start >= value.end)
                .filter(|s| {
                    !own_text
                        || starts_clause
                        || (value_clause.start <= s.start && s.end <= value_clause.end)
                })
                .collect();
            if subject.is_empty() {
                continue;
            }
            let property = found.property.as_deref().map(|p| {
                within(p, &clause)
                    .into_iter()
                    .filter(|p| p.end <= value.start || p.start >= value.end)
                    .collect::<Vec<_>>()
            });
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
            return Err(vec![ValidationFailure::NotBound {
                part: Part::Subject,
                what: super::support::describe(&claim.subject),
                reason: "the definition and its conditions are not bound to the term",
            }]);
        };
        carried.push(value.clone());
        let numeric_value = view
            .quantities
            .iter()
            .find(|quantity| quantity.start >= value.start && quantity.end <= value.end)
            .map(|quantity| quantity.start..quantity.end);
        Ok(Checked {
            anchors: vec![Anchors {
                region: clause_region(view, &spans),
                spans,
                carried,
                numeric_value,
            }],
            flags: Vec::new(),
        })
    }
}
