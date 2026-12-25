//! Procedures: every step must be in the quote and the steps must come in the order of the
//! quote (FR-039); a step the quote forbids cannot be listed as a step.

use std::ops::Range;

use super::failure::{Part, ValidationFailure};
use super::modality::comparison_sign;
use super::support::{check_conditions, parts, within, Anchors};
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{ClaimType, StructuredValue, Value};
use crate::lang::{HedgeMatch, Quantity};

#[cfg(test)]
#[path = "procedure_tests.rs"]
mod procedure_tests;

pub struct Procedure;

/// The quantities whose number stands in `place`.
fn quantities_in<'v>(view: &'v QuoteView<'_>, place: &Range<usize>) -> Vec<&'v Quantity> {
    let starts_in = |quantity: &&Quantity| place.contains(&quantity.start);
    view.quantities.iter().filter(starts_in).collect()
}

/// Whether `step` writes the quantity `quoted` of the quote, whose words stand at `place`.
fn writes(
    view: &QuoteView<'_>,
    place: &Range<usize>,
    quoted: &Quantity,
    step: &str,
    written: &Quantity,
) -> bool {
    // The word after a bare number (`add 5 and stir`) is read as an unknown unit; it does not
    // belong to the step.
    let whole = quoted.end <= place.end || quoted.unit_text.is_none();
    let bits = |uncertainty: Option<f64>| uncertainty.map(f64::to_bits);
    whole
        && quoted.value.to_bits() == written.value.to_bits()
        && bits(quoted.uncertainty) == bits(written.uncertainty)
        && same_sign(
            comparison_sign(&view.text, &(quoted.start..quoted.end)),
            comparison_sign(step, &(written.start..written.end)),
            place,
        )
}

/// Words are compared without the signs between them, so `wait >5` has the words of `wait 5`.
/// A sign before the first word of the step is left to the hedge check.
fn same_sign(
    quoted: Option<HedgeMatch>,
    written: Option<HedgeMatch>,
    place: &Range<usize>,
) -> bool {
    match (quoted, written) {
        (Some(quoted), None) => quoted.start < place.start,
        (quoted, written) => {
            quoted.map(|sign| (sign.kind, sign.bound))
                == written.map(|sign| (sign.kind, sign.bound))
        }
    }
}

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
            let written = view
                .vocabulary
                .scan_quantities(&view.language.code, step)
                .map_err(|error| vec![error.into()])?;
            let places: Vec<_> =
                view.phrase(step)
                    .into_iter()
                    .filter(|place| {
                        let quoted = quantities_in(view, place);
                        let values_match = quoted.len() == written.len()
                            && quoted.iter().zip(&written).all(|(quoted, written)| {
                                writes(view, place, quoted, step, written)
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
                numeric_value: quantities_in(view, step)
                    .first()
                    .map(|quantity| quantity.start..quantity.end.min(step.end)),
            })
            .collect();
        Ok(Checked {
            anchors,
            flags: Vec::new(),
        })
    }
}
