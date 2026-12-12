//! Comparing a claimed measure with a number found in a quote.

use super::failure::ValidationFailure;
use super::view::QuoteView;
use crate::claim::Measure;
use crate::lang::{ParsedUnit, Quantity, UnitTable};

/// How a claimed measure relates to one number of the quote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    /// The same amount of the same dimension, with the same uncertainty.
    Same,
    UncertaintyDropped,
    UncertaintyUnsupported,
    UncertaintyDiffers,
    /// The same dimension, another amount.
    OtherAmount,
    /// The same written number, another dimension.
    OtherDimension,
    UnknownUnit,
    Unrelated,
}

pub fn claim_unit(table: &UnitTable, measure: &Measure) -> Result<ParsedUnit, ValidationFailure> {
    table
        .parse(&measure.unit)
        .or_else(|| measure.unit.trim().is_empty().then(|| dimensionless(table)))
        .ok_or_else(|| ValidationFailure::UnknownUnit(measure.unit.clone()))
}

fn dimensionless(table: &UnitTable) -> ParsedUnit {
    ParsedUnit {
        dimension: vec![0; table.dimensions.len()],
        factor: 1.0,
        offset: 0.0,
    }
}

/// The unit written next to a number, or the empty unit when there is none.
pub fn quote_unit(table: &UnitTable, quantity: &Quantity) -> ParsedUnit {
    quantity
        .unit_text
        .as_deref()
        .and_then(|text| table.parse(text))
        .unwrap_or_else(|| dimensionless(table))
}

pub fn compare(
    view: &QuoteView<'_>,
    measure: &Measure,
    quantity: &Quantity,
) -> Result<Comparison, ValidationFailure> {
    let table = view.vocabulary.units();
    let claimed = claim_unit(table, measure)?;
    if quantity.unknown_unit_text.is_some() {
        return Ok(Comparison::UnknownUnit);
    }
    let written = quote_unit(table, quantity);
    if !claimed.same_dimension(&written) {
        let same_number = (measure.value - quantity.value).abs()
            <= 1e-9 * measure.value.abs().max(quantity.value.abs());
        return Ok(if same_number {
            Comparison::OtherDimension
        } else {
            Comparison::Unrelated
        });
    }
    if !UnitTable::same_quantity(measure.value, &claimed, quantity.value, &written) {
        return Ok(Comparison::OtherAmount);
    }
    Ok(match (measure.uncertainty, quantity.uncertainty) {
        (None, None) => Comparison::Same,
        (None, Some(_)) => Comparison::UncertaintyDropped,
        (Some(_), None) => Comparison::UncertaintyUnsupported,
        (Some(a), Some(b)) => {
            // An uncertainty is a difference: scale it, never shift it by a temperature offset.
            let (a, b) = (a * claimed.factor, b * written.factor);
            if (a - b).abs() <= 1e-9 * a.abs().max(b.abs()) {
                Comparison::Same
            } else {
                Comparison::UncertaintyDiffers
            }
        }
    })
}
