//! Events: a date must be bound to the quoted event, and an order of two events must be the
//! one the quote states (FR-039).

use std::ops::Range;

use super::failure::{Part, ValidationFailure};
use super::support::{
    bind, check_conditions, clause_region, describe, mentions, parts, sentence_region, within,
    Anchors, Binding,
};
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{ClaimType, OrderRelation, StructuredValue, Value};

#[cfg(test)]
#[path = "event_tests.rs"]
mod event_tests;

pub struct Event;

fn cues(view: &QuoteView<'_>, relation: OrderRelation) -> Vec<Range<usize>> {
    let id = match relation {
        OrderRelation::Before => "order_before",
        OrderRelation::After => "order_after",
    };
    view.language
        .terms
        .find_in(&view.text, &view.language.sentences)
        .into_iter()
        .filter(|hit| {
            hit.id == id && !(id == "order_after" && view.text[hit.end..].starts_with(':'))
        })
        .map(|hit| hit.start..hit.end)
        .collect()
}

/// Whether the cue places `a`, which stands before it: in the clause of the cue, or, where the cue
/// opens its clause (`A came, before B did`, in German always so with `bevor`), in the clause right
/// before it. In any other clause, and in one with an order of its own, `a` may be another event.
fn places(view: &QuoteView<'_>, a: &Range<usize>, cue: &Range<usize>) -> bool {
    let (of_a, of_cue) = (view.clause_of(a.start), view.clause_of(cue.start));
    let no_words = |from: usize, to: usize| {
        let between = view.text.get(from..to);
        between.is_some_and(|text| !text.contains(char::is_alphanumeric))
    };
    let own_order = || {
        [OrderRelation::Before, OrderRelation::After]
            .into_iter()
            .flat_map(|relation| cues(view, relation))
            .any(|other| of_a.contains(&other.start))
    };
    of_a == of_cue || no_words(of_a.end, cue.start) && !own_order()
}

/// `a cue b` or `cue b ... a`: the sentence says that `a` stands to `b` as the cue does.
fn states(view: &QuoteView<'_>, a: &Range<usize>, cue: &Range<usize>, b: &Range<usize>) -> bool {
    let sentence = view.sentence_of(cue.start);
    let leading = view.text[sentence.start..cue.start].trim().is_empty();
    (a.end <= cue.start && cue.end <= b.start && places(view, a, cue))
        || (leading && cue.end <= b.start && b.end <= a.start)
}

impl Validator for Event {
    fn claim_type(&self) -> ClaimType {
        ClaimType::Event
    }

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>> {
        let found = parts(view, claim)?;
        match &claim.value {
            Value::Date(date) => {
                let candidates: Vec<Range<usize>> = view
                    .dates
                    .iter()
                    .filter(|token| date.is_covered_by(&token.date))
                    .map(|token| token.start..token.end)
                    .collect();
                if candidates.is_empty() {
                    return Err(vec![ValidationFailure::Unsupported {
                        part: Part::Date,
                        what: format!("{date:?}"),
                    }]);
                }
                let competitors: Vec<Range<usize>> =
                    view.dates.iter().map(|t| t.start..t.end).collect();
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
                Ok(Checked {
                    anchors: vec![Anchors {
                        region: clause,
                        spans,
                        carried,
                        numeric_value: Some(value),
                    }],
                    flags: Vec::new(),
                })
            }
            Value::Order { relation, other } => {
                let others = mentions(view, other, Part::Value).map_err(|f| vec![f])?;
                if others.is_empty() {
                    return Err(vec![ValidationFailure::Unsupported {
                        part: Part::Value,
                        what: describe(other),
                    }]);
                }
                let inverse = match relation {
                    OrderRelation::Before => OrderRelation::After,
                    OrderRelation::After => OrderRelation::Before,
                };
                let direct = cues(view, *relation);
                let flipped = cues(view, inverse);
                let supported = found.subject.iter().find_map(|s| {
                    others.iter().find_map(|o| {
                        let same_sentence = |cue: &Range<usize>| {
                            view.sentence_of(s.start) == view.sentence_of(o.start)
                                && view.sentence_of(s.start) == view.sentence_of(cue.start)
                        };
                        let cue = direct
                            .iter()
                            .find(|c| same_sentence(c) && states(view, s, c, o))
                            .or_else(|| {
                                flipped
                                    .iter()
                                    .find(|c| same_sentence(c) && states(view, o, c, s))
                            })?;
                        Some((s.clone(), o.clone(), cue.clone()))
                    })
                });
                let Some((subject, other, cue)) = supported else {
                    return Err(vec![ValidationFailure::Unsupported {
                        part: Part::Value,
                        what: format!("{relation:?} {}", describe(other)),
                    }]);
                };
                let spans = vec![subject, other, cue];
                let sentence = sentence_region(view, &spans);
                let carried = check_conditions(view, claim, &sentence, &[])?;
                Ok(Checked {
                    anchors: vec![Anchors {
                        region: clause_region(view, &spans),
                        spans,
                        carried,
                        numeric_value: None,
                    }],
                    flags: Vec::new(),
                })
            }
            _ => Err(vec![ValidationFailure::WrongShape {
                ty: ClaimType::Event,
                expected: "a date or an order of events",
            }]),
        }
    }
}
