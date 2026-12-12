//! What assessments and opinions share: a position is attributed to its holder (FR-054) and,
//! for an assessment, dated (FR-060); it states what the quote says and is never a fact.

use super::failure::{Part, ValidationFailure, ValidationFlag};
use super::support::{check_conditions, clause_region, mentions, parts, within, Anchors};
use super::view::QuoteView;
use super::Checked;
use crate::claim::{Atom, ClaimType, StructuredValue, Value};

#[cfg(test)]
#[path = "position_tests.rs"]
mod position_tests;

pub fn check_position(
    ty: ClaimType,
    view: &QuoteView<'_>,
    claim: &StructuredValue,
    needs_date: bool,
) -> Result<Checked, Vec<ValidationFailure>> {
    let mut failures = Vec::new();
    let holder = claim
        .position
        .as_ref()
        .map(|p| p.holder.trim().to_owned())
        .filter(|h| !h.is_empty());
    if holder.is_none() {
        failures.push(ValidationFailure::Missing(Part::Holder));
    }
    if needs_date
        && claim.position.as_ref().is_none_or(|p| p.given_on.is_none())
        && holder.is_some()
    {
        failures.push(ValidationFailure::Missing(Part::Date));
    }
    if !failures.is_empty() {
        return Err(failures);
    }
    let found = parts(view, claim)?;
    let Value::Text(statement) = &claim.value else {
        return Err(vec![ValidationFailure::WrongShape {
            ty,
            expected: "the stated position as text",
        }]);
    };
    let places =
        mentions(view, &Atom::Surface(statement.clone()), Part::Value).map_err(|f| vec![f])?;
    if places.is_empty() {
        return Err(vec![ValidationFailure::Unsupported {
            part: Part::Value,
            what: statement.clone(),
        }]);
    }
    let mut selected = None;
    let mut condition_failures = None;
    for value in &places {
        let subject = within(&found.subject, &view.clause_of(value.start));
        if subject.is_empty() {
            continue;
        }
        let property = found
            .property
            .as_deref()
            .map(|property| within(property, &view.clause_of(value.start)));
        if property.as_ref().is_some_and(Vec::is_empty) {
            continue;
        }
        let mut spans = vec![subject[0].clone()];
        if let Some(property) = &property {
            spans.extend(property.iter().cloned());
        }
        spans.push(value.clone());
        let clause = clause_region(view, &spans);
        let carried = match check_conditions(view, claim, &clause, std::slice::from_ref(value)) {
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
            reason: "the position and its conditions are not bound to the subject",
        }]);
    };
    let number = view
        .quantities
        .iter()
        .find(|quantity| quantity.start >= value.start && quantity.end <= value.end)
        .map(|quantity| quantity.start..quantity.end);
    carried.push(value);
    let holder_named = holder
        .as_deref()
        .is_some_and(|h| !view.phrase(h).is_empty());
    Ok(Checked {
        anchors: vec![Anchors {
            region: clause_region(view, &spans),
            spans,
            carried,
            numeric_value: number,
        }],
        flags: if holder_named {
            Vec::new()
        } else {
            vec![ValidationFlag::HolderNotInQuote]
        },
    })
}
