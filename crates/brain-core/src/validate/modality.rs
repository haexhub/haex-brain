//! Negation and hedging (FR-040): what the quote negates or reserves must be reflected in the
//! claim's polarity and qualification, otherwise the claim is refused.

use std::collections::BTreeSet;
use std::ops::Range;

use super::failure::{ValidationFailure, ValidationFlag};
use super::support::Anchors;
use super::view::QuoteView;
use crate::claim::{Polarity, StructuredValue};
use crate::lang::text::words;
use crate::lang::{BoundRelation, DateToken, HedgeKind, HedgeMatch};

#[cfg(test)]
#[path = "hedge_position_tests.rs"]
mod hedge_position_tests;

/// How many words an approximation or a bound may stand from the number it qualifies.
const NUMERIC_HEDGE_WINDOW_WORDS: usize = 3;

fn inside(inner: &Range<usize>, outer: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

pub fn check(
    view: &QuoteView<'_>,
    claim: &StructuredValue,
    anchors: &Anchors,
) -> (Vec<ValidationFailure>, Vec<ValidationFlag>) {
    let mut failures = Vec::new();
    let mut flags = Vec::new();
    check_negation(view, claim, anchors, &mut failures, &mut flags);
    check_hedges(view, claim, anchors, &mut failures);
    (failures, flags)
}

fn check_negation(
    view: &QuoteView<'_>,
    claim: &StructuredValue,
    anchors: &Anchors,
    failures: &mut Vec<ValidationFailure>,
    flags: &mut Vec<ValidationFlag>,
) {
    let relevant: Vec<Range<usize>> =
        view.language
            .negation
            .find(&view.text, &view.language.sentences)
            .into_iter()
            .filter(|cue| {
                let span = cue.start..cue.end;
                inside(&span, &anchors.region)
                    && !anchors.carried.iter().any(|c| inside(&span, c))
                    && anchors.spans.iter().any(|a| {
                        a.end <= cue.start || (a.start >= cue.end && a.start < cue.scope_end)
                    })
            })
            .map(|cue| cue.start..cue.end)
            .collect();
    match (claim.polarity, relevant.first()) {
        (Polarity::Affirmed, Some(first)) => failures.push(ValidationFailure::NegationDropped {
            cue: view.text[first.clone()].to_owned(),
        }),
        (Polarity::Negated, None) => failures.push(ValidationFailure::NegationUnsupported),
        (Polarity::Negated, Some(_)) if relevant.len() > 1 => {
            flags.push(ValidationFlag::AmbiguousNegation);
        }
        _ => {}
    }
}

/// Whether a cue stands within the window of words around the number it qualifies.
fn near_number(view: &QuoteView<'_>, cue: &Range<usize>, number: &Range<usize>) -> bool {
    let all = words(&view.text);
    let words_between = |from: usize, to: usize| {
        all.iter()
            .filter(|w| w.start >= from && w.end <= to)
            .count()
    };
    if cue.end <= number.start {
        words_between(cue.end, number.start) <= NUMERIC_HEDGE_WINDOW_WORDS
    } else if number.end <= cue.start {
        words_between(number.end, cue.start) <= NUMERIC_HEDGE_WINDOW_WORDS
    } else {
        true
    }
}

/// The bound or approximation a comparison sign right before the number states: `< 5`, `~5`.
pub(super) fn comparison_sign(text: &str, number: &Range<usize>) -> Option<HedgeMatch> {
    const SIGNS: [(&str, Option<BoundRelation>); 9] = [
        ("<=", Some(BoundRelation::AtMost)),
        (">=", Some(BoundRelation::AtLeast)),
        ("≤", Some(BoundRelation::AtMost)),
        ("≥", Some(BoundRelation::AtLeast)),
        ("<", Some(BoundRelation::LessThan)),
        (">", Some(BoundRelation::GreaterThan)),
        ("≈", None),
        ("∼", None),
        ("~", None),
    ];
    let before = text[..number.start].trim_end();
    let (sign, bound) = SIGNS.iter().find(|(sign, _)| before.ends_with(sign))?;
    let start = before.len() - sign.len();
    let previous = text[..start].chars().next_back();
    let arrow = *sign == ">" && matches!(previous, Some('-' | '='));
    // TeX writes a no-break space as `of~5~kg`.
    let tie = *sign == "~" && previous.is_some_and(char::is_alphanumeric);
    (!arrow && !tie).then_some(HedgeMatch {
        start,
        end: before.len(),
        kind: bound.map_or(HedgeKind::Approximation, |_| HedgeKind::Bound),
        bound: *bound,
        trailing: false,
        opens_phrase: false,
    })
}

/// Whether a cue outside `region` still hedges it: a comma sets it off as a segment of its own
/// right next to the region (`Probably, ...`, `..., according to Smith`).
fn set_off_beside(view: &QuoteView<'_>, cue: &HedgeMatch, region: &Range<usize>) -> bool {
    let segment = view.clause_of(cue.start);
    let sentence = view.sentence_of(cue.start);
    let between = if segment.end <= region.start {
        segment.end..region.start
    } else if region.end <= segment.start {
        region.end..segment.start
    } else {
        return false;
    };
    let is_blank = |range: Range<usize>| !view.text[range].contains(char::is_alphanumeric);
    inside(region, &sentence)
        && is_blank(between)
        && is_blank(segment.start..cue.start)
        && (cue.opens_phrase || is_blank(cue.end..segment.end.max(cue.end)))
}

/// `May` the month, not the verb: written as the month is, or part of a date (`MAY 2020`).
fn is_month(view: &QuoteView<'_>, cue: &HedgeMatch) -> bool {
    let of_date = |date: &DateToken| date.start <= cue.start && cue.end <= date.end;
    if view.dates.iter().any(of_date) {
        return true;
    }
    let word = &view.text[cue.start..cue.end];
    let term = view.language.terms.find_by_form(word);
    term.is_some_and(|term| term.domain == "calendar")
}

fn check_hedges(
    view: &QuoteView<'_>,
    claim: &StructuredValue,
    anchors: &Anchors,
    failures: &mut Vec<ValidationFailure>,
) {
    let mut present: BTreeSet<HedgeKind> = BTreeSet::new();
    let mut present_bounds: BTreeSet<BoundRelation> = BTreeSet::new();
    let mut dropped: Vec<(Range<usize>, HedgeKind)> = Vec::new();
    let sign = anchors
        .numeric_value
        .as_ref()
        .and_then(|number| comparison_sign(&view.text, number));
    let words = view
        .language
        .hedges
        .find(&view.text, &view.language.sentences);
    for cue in words.into_iter().chain(sign) {
        let span = cue.start..cue.end;
        let within = inside(&span, &anchors.region);
        if is_month(view, &cue) || !(within || set_off_beside(view, &cue, &anchors.region)) {
            continue;
        }
        let relevant = match cue.kind {
            HedgeKind::Approximation | HedgeKind::Bound if !within => false,
            HedgeKind::Approximation => anchors
                .numeric_value
                .as_ref()
                .is_some_and(|number| near_number(view, &span, number)),
            HedgeKind::Bound => anchors.numeric_value.as_ref().is_some_and(|number| {
                (span.end <= number.start
                    || (cue.trailing
                        && number.end <= span.start
                        && !view.quantities.iter().any(|quantity| {
                            quantity.start >= span.end
                                && quantity.start - span.end < span.start - number.end
                        })))
                    && near_number(view, &span, number)
            }),
            _ => true,
        };
        if !relevant {
            continue;
        }
        present.insert(cue.kind);
        if let Some(bound) = cue.bound {
            present_bounds.insert(bound);
        }
        let carried = anchors.carried.iter().any(|c| inside(&span, c));
        let bound_matches = cue
            .bound
            .is_none_or(|bound| claim.bound_qualifiers.contains(&bound));
        if !carried && (!claim.qualification.contains(&cue.kind) || !bound_matches) {
            dropped.push((span, cue.kind));
        }
    }
    let mut reported = BTreeSet::new();
    for (span, kind) in dropped {
        if reported.insert(kind) {
            failures.push(ValidationFailure::HedgeDropped {
                cue: view.text[span].to_owned(),
                kind,
            });
        }
    }
    for kind in &claim.qualification {
        if !present.contains(kind) {
            failures.push(ValidationFailure::HedgeUnsupported(*kind));
        }
    }
    for bound in &claim.bound_qualifiers {
        if !present_bounds.contains(bound) {
            failures.push(ValidationFailure::HedgeUnsupported(HedgeKind::Bound));
        }
    }
}
