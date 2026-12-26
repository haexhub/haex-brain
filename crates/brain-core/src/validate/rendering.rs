//! A machine-made wording of a structured claim, in any language (FR-038). Words differ between
//! languages, so only what code can compare is checked: numbers with their units, dates, versions,
//! negation and reservations. A wording that fails is not stored, so a doubt costs only a wording.

use std::collections::BTreeSet;
use std::ops::Range;

use super::failure::{Part, ValidationFailure};
use super::modality;
use super::support::{require, Anchors};
use super::view::QuoteView;
use crate::claim::{Atom, StructuredValue, Value};
use crate::lang::Vocabulary;

#[cfg(test)]
#[path = "rendering_tests.rs"]
mod tests;

/// Whether `text` in `language` has every number, date and version of `claim` and no other, and
/// negates and hedges as the claim does.
pub fn check_rendering(
    vocabulary: &Vocabulary,
    claim: &StructuredValue,
    text: &str,
    language: &str,
) -> Result<(), Vec<ValidationFailure>> {
    let view = QuoteView::new(vocabulary, language, text).map_err(|failure| vec![failure])?;
    let mut failures = Vec::new();
    let mut known: Vec<Range<usize>> = Vec::new();
    let mut numeric_value = None;
    for (part, atom) in atoms(claim) {
        if matches!(atom, Atom::Measure(_) | Atom::Version(_)) {
            match require(&view, &atom, part) {
                Ok(found) => {
                    if part == Part::Value {
                        numeric_value = found.first().cloned();
                    }
                    known.extend(found);
                }
                Err(failure) => failures.push(failure),
            }
        }
    }
    if let Value::Date(date) = &claim.value {
        let found: Vec<_> = view
            .dates
            .iter()
            .filter(|token| date.is_covered_by(&token.date))
            .map(|token| token.start..token.end)
            .collect();
        if found.is_empty() {
            failures.push(ValidationFailure::Unsupported {
                part: Part::Date,
                what: format!("{date:?}"),
            });
        }
        numeric_value = found.first().cloned();
        known.extend(found);
    }
    let words = words(claim);
    let expected: BTreeSet<&str> = words
        .iter()
        .flat_map(|text| numbers(text))
        .map(|(_, number)| number)
        .collect();
    let mut given = BTreeSet::new();
    for (span, number) in numbers(&view.text) {
        given.insert(number);
        let is_known = known
            .iter()
            .any(|known| known.start <= span.start && span.end <= known.end);
        if !is_known && !expected.contains(number) {
            failures.push(ValidationFailure::ValueMismatch {
                claimed: "no such number".into(),
                found: vec![number.to_owned()],
            });
        }
    }
    failures.extend(
        expected
            .difference(&given)
            .map(|number| ValidationFailure::Unsupported {
                part: Part::Value,
                what: (*number).to_owned(),
            }),
    );
    let whole = Anchors {
        region: 0..view.text.len(),
        spans: std::iter::once(0..0).collect(),
        carried: Vec::new(),
        numeric_value,
    };
    // A negation or hedge in the claim's own words, such as `without friction`, comes back in the
    // wording in words that cannot be matched, so a cue there proves nothing.
    let (negates, hedges) = cues(vocabulary, &words)?;
    failures.extend(
        modality::check(&view, claim, &whole)
            .0
            .into_iter()
            .filter(|failure| match failure {
                ValidationFailure::NegationDropped { .. } => !negates,
                ValidationFailure::HedgeDropped { .. } => !hedges,
                _ => true,
            }),
    );
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

/// Every atom of the claim; a measured value counts as one.
fn atoms(claim: &StructuredValue) -> Vec<(Part, Atom)> {
    let mut atoms = vec![(Part::Subject, claim.subject.clone())];
    atoms.extend(claim.property.iter().map(|a| (Part::Property, a.clone())));
    atoms.extend(claim.scope.iter().map(|a| (Part::Scope, a.clone())));
    atoms.extend(
        claim
            .qualifiers
            .iter()
            .map(|a| (Part::Qualifier, a.clone())),
    );
    match &claim.value {
        Value::Measure(measure) => atoms.push((Part::Value, Atom::Measure(measure.clone()))),
        Value::Order { other, .. } => atoms.push((Part::Value, other.clone())),
        _ => {}
    }
    atoms
}

/// The parts of the claim that are written out in the language of its quote.
fn words(claim: &StructuredValue) -> Vec<String> {
    let mut words: Vec<String> = atoms(claim)
        .into_iter()
        .filter_map(|(_, atom)| match atom {
            Atom::Surface(text) => Some(text),
            _ => None,
        })
        .collect();
    match &claim.value {
        Value::Text(text) | Value::Expression(text) => words.push(text.clone()),
        Value::Steps(steps) => words.extend(steps.iter().cloned()),
        _ => {}
    }
    words
}

/// The runs of digits in `text`, without leading zeros.
fn numbers(text: &str) -> Vec<(Range<usize>, &str)> {
    let mut found = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, c.is_ascii_digit()) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                let run = &text[from..at];
                let number = run.trim_start_matches('0');
                let zero = &run[run.len() - 1..];
                found.push((from..at, if number.is_empty() { zero } else { number }));
                start = None;
            }
            _ => {}
        }
    }
    found
}

/// Whether `texts` negate and whether they hedge, in any language that is known.
fn cues(vocabulary: &Vocabulary, texts: &[String]) -> Result<(bool, bool), Vec<ValidationFailure>> {
    let (mut negates, mut hedges) = (false, false);
    for code in vocabulary.language_codes() {
        let language = vocabulary
            .language(code)
            .map_err(|error| vec![error.into()])?;
        for text in texts {
            negates |= !language.negation.find(text, &language.sentences).is_empty();
            hedges |= !language.hedges.find(text, &language.sentences).is_empty();
        }
    }
    Ok((negates, hedges))
}
