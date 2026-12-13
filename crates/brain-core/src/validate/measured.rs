//! Measured values: the number, its unit and its uncertainty must be what the quote gives, and
//! the quote must tie that number to the subject and property of the claim (FR-039). A number
//! found somewhere in the quote is not enough.

use std::ops::Range;

use super::failure::{Part, ValidationFailure, ValidationFlag};
use super::quantity::{compare, Comparison};
use super::support::{bind, check_conditions, describe, parts, within, Anchors, Binding};
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{ClaimType, Measure, StructuredValue, Value};

#[cfg(test)]
#[path = "measured_binding_tests.rs"]
mod measured_binding_tests;
#[cfg(test)]
#[path = "measured_tests.rs"]
mod measured_tests;

pub struct MeasuredValue;

fn claimed_text(measure: &Measure) -> String {
    format!("{} {}", measure.value, measure.unit)
        .trim()
        .to_owned()
}

fn written(view: &QuoteView<'_>, index: usize) -> String {
    let quantity = &view.quantities[index];
    view.text[quantity.start..quantity.end].to_owned()
}

/// Why no number of the quote is the claimed value, from the most specific cause.
fn mismatch(
    view: &QuoteView<'_>,
    measure: &Measure,
    comparisons: &[Comparison],
) -> ValidationFailure {
    let has = |wanted: Comparison| comparisons.contains(&wanted);
    if has(Comparison::UncertaintyDropped) {
        return ValidationFailure::UncertaintyDropped;
    }
    if has(Comparison::UncertaintyUnsupported) {
        return ValidationFailure::UncertaintyUnsupported;
    }
    let with = |wanted: &[Comparison]| -> Vec<String> {
        comparisons
            .iter()
            .enumerate()
            .filter(|(_, c)| wanted.contains(c))
            .map(|(i, _)| written(view, i))
            .collect()
    };
    if has(Comparison::OtherDimension) {
        let unit = view
            .quantities
            .iter()
            .zip(comparisons)
            .find(|(_, c)| **c == Comparison::OtherDimension)
            .and_then(|(q, _)| q.unit_text.clone())
            .unwrap_or_default();
        return ValidationFailure::UnitMismatch {
            claimed: measure.unit.clone(),
            found: unit,
        };
    }
    if has(Comparison::UncertaintyDiffers) || has(Comparison::OtherAmount) {
        return ValidationFailure::ValueMismatch {
            claimed: claimed_text(measure),
            found: with(&[Comparison::OtherAmount, Comparison::UncertaintyDiffers]),
        };
    }
    ValidationFailure::Unsupported {
        part: Part::Value,
        what: claimed_text(measure),
    }
}

impl Validator for MeasuredValue {
    fn claim_type(&self) -> ClaimType {
        ClaimType::MeasuredValue
    }

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>> {
        let Value::Measure(measure) = &claim.value else {
            return Err(vec![ValidationFailure::WrongShape {
                ty: ClaimType::MeasuredValue,
                expected: "a measure",
            }]);
        };
        let found = parts(view, claim)?;
        let mut comparisons = Vec::with_capacity(view.quantities.len());
        for quantity in &view.quantities {
            comparisons.push(compare(view, measure, quantity).map_err(|f| vec![f])?);
        }
        let candidates: Vec<Range<usize>> = view
            .quantities
            .iter()
            .zip(&comparisons)
            .filter(|(_, c)| **c == Comparison::Same)
            .map(|(q, _)| q.start..q.end)
            .collect();
        if candidates.is_empty() {
            if let Some(unit) = view
                .quantities
                .iter()
                .zip(&comparisons)
                .find(|(_, comparison)| **comparison == Comparison::UnknownUnit)
                .and_then(|(quantity, _)| quantity.unknown_unit_text.clone())
            {
                return Err(vec![ValidationFailure::UnknownUnit(unit)]);
            }
            return Err(vec![mismatch(view, measure, &comparisons)]);
        }
        // Numbers with a unit compete with each other; a bare number (a count, a section) only
        // competes when the claimed value is a bare number itself.
        let bare = measure.unit.trim().is_empty();
        let competitors: Vec<Range<usize>> = view
            .quantities
            .iter()
            .filter(|q| bare || q.unit_text.is_some() || q.unknown_unit_text.is_some())
            .map(|q| q.start..q.end)
            .collect();
        let anchor = found.property.as_deref().unwrap_or(&found.subject);
        let binding = Binding {
            subject: &found.subject,
            anchor,
            has_property: found.property.is_some(),
            subject_text: describe(&claim.subject),
            anchor_text: claim
                .property
                .as_ref()
                .map_or_else(|| describe(&claim.subject), describe),
        };
        let (value, clause) =
            bind(view, &candidates, &competitors, &binding).map_err(|f| vec![f])?;
        let carried = check_conditions(view, claim, &clause, std::slice::from_ref(&value))?;
        let mut spans = within(&found.subject, &clause);
        spans.extend(within(anchor, &clause));
        spans.push(value.clone());
        let mut flags = Vec::new();
        let quantity = view
            .quantities
            .iter()
            .find(|q| q.start == value.start && q.end == value.end);
        if measure.uncertainty.is_none() && quantity.is_some_and(|q| q.uncertainty.is_none()) {
            flags.push(ValidationFlag::NoUncertainty);
        }
        Ok(Checked {
            anchors: vec![Anchors {
                region: clause,
                spans,
                carried,
                numeric_value: Some(value),
            }],
            flags,
        })
    }
}
