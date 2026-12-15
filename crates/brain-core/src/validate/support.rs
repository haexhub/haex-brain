//! What the validators share: finding the parts of a claim in a quote, checking scope and
//! qualifiers, and binding a value to its subject and property.

use std::ops::Range;

use super::failure::{Part, ValidationFailure};
use super::quantity::{compare, Comparison};
use super::view::QuoteView;
use crate::claim::{Atom, Measure, StructuredValue};

/// Where in the quote a claim was found, for the negation and hedge checks.
#[derive(Debug, Clone, Default)]
pub struct Anchors {
    /// The stretch of the quote in which negation and hedging signals count.
    pub region: Range<usize>,
    /// Subject, property and value mentions.
    pub spans: Vec<Range<usize>>,
    /// Text the claim repeats literally (its value, its scope): a cue inside it is already part
    /// of what the claim says.
    pub carried: Vec<Range<usize>>,
    /// The span of a number or date, which approximations and bounds must stand next to.
    pub numeric_value: Option<Range<usize>>,
}

pub fn describe(atom: &Atom) -> String {
    match atom {
        Atom::Term(id) => format!("term {id}"),
        Atom::Surface(text) | Atom::Version(text) => text.clone(),
        Atom::Measure(m) => format!("{} {}", m.value, m.unit).trim().to_owned(),
    }
}

/// Every place in the quote that mentions the atom. `part` names the atom in failures.
pub fn mentions(
    view: &QuoteView<'_>,
    atom: &Atom,
    part: Part,
) -> Result<Vec<Range<usize>>, ValidationFailure> {
    match atom {
        Atom::Term(id) => {
            if view.language.terms.find(id).is_none() {
                return Err(ValidationFailure::UnknownTerm(id.clone()));
            }
            Ok(view
                .language
                .terms
                .find_in(&view.text, &view.language.sentences)
                .into_iter()
                .filter(|hit| hit.id == *id)
                .map(|hit| hit.start..hit.end)
                .collect())
        }
        Atom::Surface(text) => {
            if crate::lang::text::words(text).is_empty() {
                return Err(ValidationFailure::EmptyPhrase(part));
            }
            Ok(view.phrase(text))
        }
        Atom::Measure(measure) => measure_mentions(view, measure),
        Atom::Version(version) => Ok(version_mentions(&view.text, version)),
    }
}

fn measure_mentions(
    view: &QuoteView<'_>,
    measure: &Measure,
) -> Result<Vec<Range<usize>>, ValidationFailure> {
    let mut found = Vec::new();
    for quantity in &view.quantities {
        if compare(view, measure, quantity)? == Comparison::Same {
            found.push(quantity.start..quantity.end);
        }
    }
    Ok(found)
}

/// A version occurs where it is not part of a longer version or word: `18.2` is not in `18.2.0`.
fn version_mentions(text: &str, version: &str) -> Vec<Range<usize>> {
    let version = version.trim();
    if version.is_empty() {
        return Vec::new();
    }
    text.match_indices(version)
        .filter(|(start, _)| {
            let end = start + version.len();
            let before = text[..*start].chars().next_back();
            let numeric_component_before = before == Some('.')
                && text[..*start - 1]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_digit());
            let mut after = text[end..].chars();
            let (next, then) = (after.next(), after.next());
            let glued_before = before.is_some_and(|c| c.is_alphanumeric());
            let glued_after = next.is_some_and(|c| c.is_alphanumeric())
                || (next == Some('.') && then.is_some_and(|c| c.is_ascii_digit()));
            !glued_before && !numeric_component_before && !glued_after
        })
        .map(|(start, hit)| start..start + hit.len())
        .collect()
}

/// Numeric software versions in text, including multi-component forms such as `18.2.0`.
pub fn numeric_version_spans(text: &str) -> Vec<Range<usize>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].1.is_ascii_digit()
            || (i > 0 && (chars[i - 1].1.is_alphanumeric() || chars[i - 1].1 == '.'))
        {
            i += 1;
            continue;
        }
        let start = i;
        while chars.get(i).is_some_and(|(_, c)| c.is_ascii_digit()) {
            i += 1;
        }
        let mut components = 1;
        while chars.get(i).is_some_and(|(_, c)| *c == '.')
            && chars.get(i + 1).is_some_and(|(_, c)| c.is_ascii_digit())
        {
            i += 1;
            while chars.get(i).is_some_and(|(_, c)| c.is_ascii_digit()) {
                i += 1;
            }
            components += 1;
        }
        if components > 1
            && !chars
                .get(i)
                .is_some_and(|(_, c)| c.is_alphanumeric() || *c == '.')
        {
            let from = chars[start].0;
            let to = chars.get(i).map_or(text.len(), |(offset, _)| *offset);
            found.push(from..to);
        }
    }
    found
}

/// Like [`mentions`], failing with `Unsupported` when the quote has no mention.
pub fn require(
    view: &QuoteView<'_>,
    atom: &Atom,
    part: Part,
) -> Result<Vec<Range<usize>>, ValidationFailure> {
    let found = mentions(view, atom, part)?;
    if found.is_empty() {
        return Err(ValidationFailure::Unsupported {
            part,
            what: describe(atom),
        });
    }
    Ok(found)
}

/// The union of the clauses that hold `spans`.
pub fn clause_region(view: &QuoteView<'_>, spans: &[Range<usize>]) -> Range<usize> {
    let first = spans.iter().map(|s| s.start).min().unwrap_or(0);
    let last = spans.iter().map(|s| s.end).max().unwrap_or(0);
    view.clause_of(first).start..view.clause_of(last.saturating_sub(1)).end
}

/// The union of the sentences that hold `spans`.
pub fn sentence_region(view: &QuoteView<'_>, spans: &[Range<usize>]) -> Range<usize> {
    let first = spans.iter().map(|s| s.start).min().unwrap_or(0);
    let last = spans.iter().map(|s| s.end).max().unwrap_or(0);
    view.sentence_of(first).start..view.sentence_of(last.saturating_sub(1)).end
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn inside(inner: &Range<usize>, outer: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

/// Every scope and qualifier of the claim must be mentioned inside `region` and not be the very
/// text of `excluded` (the value). Returns the spans they occupy.
pub fn check_conditions(
    view: &QuoteView<'_>,
    claim: &StructuredValue,
    region: &Range<usize>,
    excluded: &[Range<usize>],
) -> Result<Vec<Range<usize>>, Vec<ValidationFailure>> {
    let mut spans = Vec::new();
    let mut failures = Vec::new();
    let conditions = claim
        .scope
        .iter()
        .map(|atom| (atom, Part::Scope))
        .chain(claim.qualifiers.iter().map(|atom| (atom, Part::Qualifier)));
    for (atom, part) in conditions {
        match mentions(view, atom, part) {
            Err(failure) => failures.push(failure),
            Ok(found) => {
                let here = found
                    .iter()
                    .find(|m| inside(m, region) && !excluded.iter().any(|e| overlaps(m, e)));
                match (here, found.is_empty()) {
                    (Some(span), _) => spans.push(span.clone()),
                    (None, true) => failures.push(ValidationFailure::Unsupported {
                        part,
                        what: describe(atom),
                    }),
                    (None, false) => failures.push(ValidationFailure::NotBound {
                        part,
                        what: describe(atom),
                        reason: "it is mentioned, but not where the value is",
                    }),
                }
            }
        }
    }
    if failures.is_empty() {
        Ok(spans)
    } else {
        Err(failures)
    }
}

/// How far `value` is from `anchor`: the bytes between them, and on a tie the value that follows
/// the anchor is nearer (`mass m = 0.50 kg`: a value follows what it is the value of).
fn distance(anchor: &Range<usize>, value: &Range<usize>) -> (usize, bool) {
    if anchor.end <= value.start {
        (value.start - anchor.end, false)
    } else {
        (anchor.start.saturating_sub(value.end), true)
    }
}

/// What binds a value to its subject and property, described for a failure.
pub struct Binding<'a> {
    pub subject: &'a [Range<usize>],
    /// The mentions of the property; the subject's when the claim has no property.
    pub anchor: &'a [Range<usize>],
    pub has_property: bool,
    pub subject_text: String,
    pub anchor_text: String,
}

/// Picks the candidate value that is bound to the claim: it lies in a clause that mentions the
/// subject (and the property), and no other value of that clause is nearer to a mention of the
/// property. `competitors` are the values of the same kind the quote has. Returns the bound
/// candidate and its clause.
pub fn bind(
    view: &QuoteView<'_>,
    candidates: &[Range<usize>],
    competitors: &[Range<usize>],
    binding: &Binding<'_>,
) -> Result<(Range<usize>, Range<usize>), ValidationFailure> {
    let mut reason = "the value is not in a clause with the subject";
    let mut part = Part::Subject;
    let mut what = binding.subject_text.clone();
    for candidate in candidates {
        let clause = view.clause_of(candidate.start);
        let in_clause = |spans: &[Range<usize>]| -> Vec<Range<usize>> {
            spans
                .iter()
                .filter(|s| inside(s, &clause))
                .cloned()
                .collect()
        };
        if in_clause(binding.subject).is_empty() {
            continue;
        }
        let anchors = in_clause(binding.anchor);
        if anchors.is_empty() {
            reason = "the value is not in a clause with the property";
            part = Part::Property;
            what = binding.anchor_text.clone();
            continue;
        }
        let rivals: Vec<&Range<usize>> =
            competitors.iter().filter(|r| inside(r, &clause)).collect();
        for anchor in &anchors {
            if binding.has_property {
                // The property occurrence must be the one that stands nearest to a mention of the
                // subject: another occurrence belongs to another subject of the clause.
                let subjects = in_clause(binding.subject);
                let coordinated = anchors.iter().any(|previous| {
                    previous.end < anchor.start
                        && ["and a", "and an", "und ein", "und eine", "und einen"]
                            .iter()
                            .any(|phrase| {
                                view.text[previous.end..anchor.start]
                                    .trim()
                                    .to_ascii_lowercase()
                                    .ends_with(phrase)
                            })
                });
                let associated = coordinated
                    || subjects.iter().any(|subject| {
                        anchors.iter().map(|a| distance(a, subject)).min()
                            == Some(distance(anchor, subject))
                    });
                if !associated {
                    reason = "the property occurrence belongs to another subject";
                    part = Part::Subject;
                    what = binding.subject_text.clone();
                    continue;
                }
                let subject_distances: Vec<_> = subjects
                    .iter()
                    .map(|subject| distance(anchor, subject))
                    .collect();
                let closest = subject_distances.iter().min();
                if closest.is_none_or(|closest| {
                    subject_distances
                        .iter()
                        .filter(|distance| *distance == closest)
                        .count()
                        != 1
                }) {
                    continue;
                }
            }
            let nearest = rivals.iter().map(|r| distance(anchor, r)).min();
            let tied = rivals
                .iter()
                .filter(|r| Some(distance(anchor, r)) == nearest)
                .count();
            if nearest == Some(distance(anchor, candidate)) {
                if tied == 1 {
                    return Ok((candidate.clone(), clause));
                }
                reason = "two values are equally near the property";
            } else {
                reason = "another value is nearer to the property";
            }
            part = if binding.has_property {
                Part::Property
            } else {
                Part::Subject
            };
            what = binding.anchor_text.clone();
        }
    }
    Err(ValidationFailure::NotBound { part, what, reason })
}

/// The mentions of subject and property found in the quote.
pub struct Parts {
    pub subject: Vec<Range<usize>>,
    pub property: Option<Vec<Range<usize>>>,
}

/// Finds subject and, when the claim has one, property; reports each that the quote lacks.
pub fn parts(
    view: &QuoteView<'_>,
    claim: &StructuredValue,
) -> Result<Parts, Vec<ValidationFailure>> {
    let mut failures = Vec::new();
    let subject = require(view, &claim.subject, Part::Subject)
        .map_err(|f| failures.push(f))
        .ok();
    let property = claim.property.as_ref().and_then(|atom| {
        require(view, atom, Part::Property)
            .map_err(|f| failures.push(f))
            .ok()
    });
    match (subject, failures.is_empty()) {
        (Some(subject), true) => Ok(Parts { subject, property }),
        _ => Err(failures),
    }
}

/// Spans of `spans` that lie inside `region`.
pub fn within(spans: &[Range<usize>], region: &Range<usize>) -> Vec<Range<usize>> {
    spans
        .iter()
        .filter(|s| inside(s, region))
        .cloned()
        .collect()
}
