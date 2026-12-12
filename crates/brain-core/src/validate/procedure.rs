//! Procedures: every step must be in the quote and the steps must come in the order of the
//! quote (FR-039); a step the quote forbids cannot be listed as a step.

use std::ops::Range;

use super::failure::{Part, ValidationFailure};
use super::support::{check_conditions, parts, Anchors};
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
        parts(view, claim)?;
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
            let places = view.phrase(step);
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
        let whole = 0..view.text.len();
        let mut carried = check_conditions(view, claim, &whole, &[])?;
        carried.extend(placed.iter().cloned());
        let anchors = placed
            .iter()
            .map(|step| Anchors {
                region: view.clause_of(step.start),
                spans: vec![step.clone()],
                carried: carried.clone(),
                numeric_value: None,
            })
            .collect();
        Ok(Checked {
            anchors,
            flags: Vec::new(),
        })
    }
}
