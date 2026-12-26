//! A machine-made wording of a structured claim, in any language (FR-038). Words differ between
//! languages, so only what code can compare is checked: numbers with their units, dates, versions,
//! negation and reservations. A wording that fails is not stored, so a doubt costs only a wording.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::failure::{Part, ValidationFailure};
use super::modality;
use super::quantity::{compare, Comparison};
use super::support::{require, Anchors};
use super::view::QuoteView;
use crate::claim::{Atom, Measure, Polarity, StructuredValue, Value};
use crate::lang::numbers::superscript;
use crate::lang::{BoundRelation, HedgeKind, Quantity, Vocabulary};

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
    let mut spans = Spans::default();
    let mut numeric_value = None;
    for (part, atom) in atoms(claim) {
        if matches!(atom, Atom::Measure(_) | Atom::Version(_)) {
            match require(&view, &atom, part) {
                Ok(found) => {
                    if part == Part::Value {
                        numeric_value = found.first().cloned();
                    }
                    spans.add(found);
                }
                Err(failure) => failures.push(failure),
            }
        }
    }
    if let Value::Date(date) = &claim.value {
        // A finer date would say more than the claim does.
        let found: Vec<_> = view
            .dates
            .iter()
            .filter(|token| token.date == *date)
            .map(|token| token.start..token.end)
            .collect();
        if found.is_empty() {
            failures.push(ValidationFailure::Unsupported {
                part: Part::Date,
                what: format!("{date:?}"),
            });
        }
        numeric_value = found.first().cloned();
        spans.taken.extend(found.iter().cloned());
        spans.known.extend(found);
    }
    let whole = Anchors {
        region: 0..view.text.len(),
        spans: std::iter::once(0..0).collect(),
        carried: Vec::new(),
        numeric_value,
    };
    // The claim does not say in which language its words are, so they are read in each: `0,5` is
    // one number in German and two in English. One reading must agree with the numbers in full; a
    // cue counts when any reading has it.
    let words = words(claim);
    let mut figure_failures = Vec::new();
    let mut own = Cues::default();
    let mut name_negates = false;
    for code in vocabulary.language_codes() {
        let texts = words
            .iter()
            .map(|(_, text)| QuoteView::new(vocabulary, code, text))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|failure| vec![failure])?;
        name_negates |= words
            .iter()
            .zip(&texts)
            .any(|((part, _), text)| *part != Part::Value && negations(text) > 0);
        figure_failures
            .push(compare_figures(&texts, &view, &spans).map_err(|failure| vec![failure])?);
        own.raise_to(&Cues::of(&texts));
    }
    failures.extend(
        figure_failures
            .into_iter()
            .min_by_key(Vec::len)
            .unwrap_or_default(),
    );
    let modality = modality::check(&view, claim, &whole).0;
    failures.extend(compare_cues(claim, own, &view, modality));
    if name_negates {
        // `with its suspension it does not …` has as many negations as `without its suspension it
        // does …`: nothing tells which part of the wording is negated.
        failures.push(ValidationFailure::NegationUnsupported);
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

/// Where the wording has the measures, versions and dates of the claim.
#[derive(Default)]
struct Spans {
    known: Vec<Range<usize>>,
    /// Every date and the first of each other. A number in a name must stand elsewhere: the 20 of
    /// `Apollo 20` is not that of `20 July`.
    taken: Vec<Range<usize>>,
}

impl Spans {
    fn add(&mut self, found: Vec<Range<usize>>) {
        self.taken.extend(found.first().cloned());
        self.known.extend(found);
    }
}

fn hold(spans: &[Range<usize>], position: usize) -> bool {
    spans.iter().any(|span| span.contains(&position))
}

/// A number as it is written, with its place.
enum Figure {
    Amount(Quantity),
    /// Digits that are no number of their own, such as in `CO2` or `x²`.
    Digits(usize, String),
}

impl Figure {
    fn start(&self) -> usize {
        match self {
            Self::Amount(quantity) => quantity.start,
            Self::Digits(start, _) => *start,
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Amount(quantity) => {
                let unit = quantity.unit_text.as_deref().unwrap_or_default();
                format!("{} {unit}", quantity.value).trim_end().to_owned()
            }
            Self::Digits(_, digits) => digits.clone(),
        }
    }

    /// Whether the wording's `other` says the same. A word after a number that is no known unit
    /// counts for nothing: it has another form in another language.
    fn agrees(&self, other: &Self, view: &QuoteView<'_>) -> Result<bool, ValidationFailure> {
        match (self, other) {
            (Self::Amount(own), Self::Amount(other)) => {
                let own = Measure {
                    value: own.value,
                    unit: own.unit_text.clone().unwrap_or_default(),
                    uncertainty: own.uncertainty,
                };
                Ok(compare(view, &own, other)? == Comparison::Same)
            }
            (Self::Digits(_, own), Self::Digits(_, other)) => Ok(own == other),
            _ => Ok(false),
        }
    }
}

fn figures(view: &QuoteView<'_>) -> Vec<Figure> {
    let is_digit = |c: char| c.is_ascii_digit() || superscript(c).is_some();
    let mut read = Vec::new();
    let mut found = Vec::new();
    for quantity in &view.quantities {
        let word = quantity.unknown_unit_text.as_ref().map_or(0, String::len);
        read.push(quantity.start..quantity.end - word);
        found.push(Figure::Amount(Quantity {
            unknown_unit_text: None,
            ..quantity.clone()
        }));
    }
    let mut digits = String::new();
    for (at, c) in view.text.char_indices().chain([(view.text.len(), ' ')]) {
        if is_digit(c) && !hold(&read, at) {
            digits.push(c);
        } else if !digits.is_empty() {
            found.push(Figure::Digits(
                at - digits.len(),
                std::mem::take(&mut digits),
            ));
        }
    }
    found
}

/// The numbers in the claim's own words against those of the wording that are not known already.
fn compare_figures(
    texts: &[QuoteView<'_>],
    view: &QuoteView<'_>,
    spans: &Spans,
) -> Result<Vec<ValidationFailure>, ValidationFailure> {
    let expected: Vec<Figure> = texts.iter().flat_map(figures).collect();
    let given = figures(view);
    let mut has = vec![false; expected.len()];
    let mut failures = Vec::new();
    for figure in &given {
        let mut agrees = false;
        for (own, has) in expected.iter().zip(&mut has) {
            if own.agrees(figure, view)? {
                agrees = true;
                *has |= !hold(&spans.taken, figure.start());
            }
        }
        if !agrees && !hold(&spans.known, figure.start()) {
            failures.push(ValidationFailure::ValueMismatch {
                claimed: "no such number".into(),
                found: vec![figure.describe()],
            });
        }
    }
    for (own, _) in expected.iter().zip(has).filter(|(_, has)| !has) {
        failures.push(ValidationFailure::Unsupported {
            part: Part::Value,
            what: own.describe(),
        });
    }
    Ok(failures)
}

type Hedge = (HedgeKind, Option<BoundRelation>);

/// How often texts negate and hedge, in words and signs.
#[derive(Default)]
struct Cues {
    negations: usize,
    hedges: BTreeMap<Hedge, usize>,
}

impl Cues {
    fn of(texts: &[QuoteView<'_>]) -> Self {
        let mut cues = Self::default();
        for view in texts {
            let (text, rules) = (&view.text, &view.language.sentences);
            cues.negations += negations(view);
            let signs = view
                .quantities
                .iter()
                .filter_map(|number| modality::comparison_sign(text, &(number.start..number.end)));
            for cue in view
                .language
                .hedges
                .find(text, rules)
                .into_iter()
                .chain(signs)
            {
                *cues.hedges.entry((cue.kind, cue.bound)).or_default() += 1;
            }
        }
        cues
    }

    fn raise_to(&mut self, other: &Self) {
        self.negations = self.negations.max(other.negations);
        for (hedge, count) in &other.hedges {
            let own = self.hedges.entry(*hedge).or_default();
            *own = (*own).max(*count);
        }
    }
}

fn negations(view: &QuoteView<'_>) -> usize {
    let language = view.language;
    let found = language.negation.find(&view.text, &language.sentences);
    found.len()
}

/// The failures of the negation and hedge check. A cue in the claim's own words, such as `is not
/// soluble`, comes back in words that cannot be matched, so for its kind the cues are counted.
fn compare_cues(
    claim: &StructuredValue,
    own: Cues,
    view: &QuoteView<'_>,
    mut failures: Vec<ValidationFailure>,
) -> Vec<ValidationFailure> {
    let given = Cues::of(std::slice::from_ref(view));
    if own.negations > 0 {
        failures.retain(|failure| {
            !matches!(
                failure,
                ValidationFailure::NegationDropped { .. } | ValidationFailure::NegationUnsupported
            )
        });
        let expected = own.negations + usize::from(claim.polarity == Polarity::Negated);
        if given.negations != expected {
            failures.push(ValidationFailure::NegationUnsupported);
        }
    }
    let kinds: BTreeSet<HedgeKind> = own.hedges.keys().map(|(kind, _)| *kind).collect();
    for kind in kinds {
        failures.retain(|failure| {
            !matches!(failure, ValidationFailure::HedgeDropped { kind: found, .. } if *found == kind)
        });
        let of_kind = |hedges: &BTreeMap<Hedge, usize>| -> BTreeMap<Hedge, usize> {
            let hedges = hedges.iter().filter(|((found, _), _)| *found == kind);
            hedges.map(|(hedge, count)| (*hedge, *count)).collect()
        };
        let mut expected = of_kind(&own.hedges);
        if claim.qualification.contains(&kind) && kind != HedgeKind::Bound {
            *expected.entry((kind, None)).or_default() += 1;
        }
        if kind == HedgeKind::Bound {
            for bound in &claim.bound_qualifiers {
                *expected.entry((kind, Some(*bound))).or_default() += 1;
            }
        }
        if of_kind(&given.hedges) != expected {
            failures.push(ValidationFailure::HedgeUnsupported(kind));
        }
    }
    failures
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
fn words(claim: &StructuredValue) -> Vec<(Part, String)> {
    let mut words: Vec<(Part, String)> = atoms(claim)
        .into_iter()
        .filter_map(|(part, atom)| match atom {
            Atom::Surface(text) => Some((part, text)),
            _ => None,
        })
        .collect();
    match &claim.value {
        Value::Text(text) | Value::Expression(text) => words.push((Part::Value, text.clone())),
        Value::Steps(steps) => words.extend(steps.iter().map(|step| (Part::Value, step.clone()))),
        _ => {}
    }
    words
}
