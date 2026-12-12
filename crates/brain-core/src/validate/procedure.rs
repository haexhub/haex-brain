//! Procedures: every step must be in the quote and the steps must come in the order of the
//! quote (FR-039); a step the quote forbids cannot be listed as a step.

use std::ops::Range;

use super::failure::{Part, ValidationFailure};
use super::support::{check_conditions, parts, within, Anchors};
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{ClaimType, StructuredValue, Value};

#[cfg(test)]
#[path = "procedure_tests.rs"]
mod procedure_tests;

pub struct Procedure;

impl Validator for Procedure {
    fn claim_type(&self) -> ClaimType {
        ClaimType::Procedure
    }

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>> {
        let found = parts(view, claim)?;
        let steps = match &claim.value {
            Value::Steps(steps) if !steps.is_empty() => steps,
            _ => {
                return Err(vec![ValidationFailure::WrongShape {
                    ty: ClaimType::Procedure,
                    expected: "at least one step",
                }])
            }
        };
        let mut failures = Vec::new();
        let mut placed: Vec<Range<usize>> = Vec::new();
        let mut from = 0;
        for step in steps {
            let step_numbers = view.language.numbers.scan(step);
            let places: Vec<_> = view
                .phrase(step)
                .into_iter()
                .filter(|place| {
                    let quoted: Vec<_> = view
                        .quantities
                        .iter()
                        .filter(|quantity| {
                            quantity.start >= place.start && quantity.end <= place.end
                        })
                        .collect();
                    let values_match = quoted.len() == step_numbers.len()
                        && quoted.iter().zip(&step_numbers).all(|(quantity, number)| {
                            quantity.value.to_bits() == number.value.to_bits()
                        });
                    let first_step = placed.is_empty();
                    let introduced = !first_step
                        || !within(&found.subject, &view.sentence_of(place.start)).is_empty();
                    values_match && introduced
                })
                .collect();
            if places.is_empty() {
                failures.push(ValidationFailure::Unsupported {
                    part: Part::Value,
                    what: step.clone(),
                });
                continue;
            }
            match places.iter().find(|p| p.start >= from) {
                Some(place) => {
                    from = place.end;
                    placed.push(place.clone());
                }
                None => failures.push(ValidationFailure::StepsOutOfOrder(step.clone())),
            }
        }
        if !failures.is_empty() {
            return Err(failures);
        }
        let region = found
            .subject
            .iter()
            .chain(&placed)
            .map(|span| span.start)
            .min()
            .unwrap_or(0)
            ..found
                .subject
                .iter()
                .chain(&placed)
                .map(|span| span.end)
                .max()
                .unwrap_or(0);
        let mut carried = check_conditions(view, claim, &region, &placed)?;
        carried.extend(placed.iter().cloned());
        let anchors = placed
            .iter()
            .map(|step| Anchors {
                region: view.clause_of(step.start),
                spans: vec![step.clone()],
                carried: carried.clone(),
                numeric_value: view
                    .quantities
                    .iter()
                    .find(|quantity| quantity.start >= step.start && quantity.end <= step.end)
                    .map(|quantity| quantity.start..quantity.end),
            })
            .collect();
        Ok(Checked {
            anchors,
            flags: Vec::new(),
        })
    }
}
