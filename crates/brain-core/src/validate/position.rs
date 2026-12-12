//! What assessments and opinions share: a position is attributed to its holder (FR-054) and,
//! for an assessment, dated (FR-060); it states what the quote says and is never a fact.

use super::failure::{Part, ValidationFailure, ValidationFlag};
use super::support::{
    check_conditions, clause_region, mentions, parts, sentence_region, within, Anchors,
};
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
    let bound = places.iter().find_map(|value| {
        let subject = within(&found.subject, &view.sentence_of(value.start));
        subject.first().map(|s| (value.clone(), s.clone()))
    });
    let Some((value, subject)) = bound else {
        return Err(vec![ValidationFailure::NotBound {
            part: Part::Subject,
            what: super::support::describe(&claim.subject),
            reason: "the position is not in the sentence of its subject",
        }]);
    };
    let spans = vec![subject, value.clone()];
    let sentence = sentence_region(view, &spans);
    let mut carried = check_conditions(view, claim, &sentence, std::slice::from_ref(&value))?;
    carried.push(value);
    let holder_named = holder
        .as_deref()
        .is_some_and(|h| !view.phrase(h).is_empty());
    Ok(Checked {
        anchors: vec![Anchors {
            region: clause_region(view, &spans),
            spans,
            carried,
            numeric_value: None,
        }],
        flags: if holder_named {
            Vec::new()
        } else {
            vec![ValidationFlag::HolderNotInQuote]
        },
    })
}
