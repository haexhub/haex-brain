//! The rule-based comparison of two structured facts (FR-041): same subject and property, values
//! that cannot both hold, and nothing in frame, period or scope that keeps them apart.

use super::{Certainty, ComparedClaim, Comparison, Difference, Reason, Rules};
use crate::claim::{
    atom_key, atoms_key, fold, value_key, ClaimKind, ClaimType, Measure, Polarity, StructuredValue,
    Value,
};
use crate::lang::{BoundRelation, HedgeKind, UnitTable};

pub fn compare(rules: &Rules<'_>, a: &ComparedClaim, b: &ComparedClaim) -> Comparison {
    let (Some(left), Some(right)) = (&a.value, &b.value) else {
        return Comparison::Unrelated;
    };
    if a.kind != ClaimKind::Fact
        || b.kind != ClaimKind::Fact
        || question(rules.units, (a, left)) != question(rules.units, (b, right))
    {
        return Comparison::Unrelated;
    }
    let Some(reason) = conflict(rules.units, left, right) else {
        return Comparison::Compatible;
    };
    let certainty = if reason == Reason::Unclear || is_hedged(left) || is_hedged(right) {
        Certainty::Possible
    } else {
        Certainty::Confirmed
    };
    match difference(rules, (a, left), (b, right)) {
        Some(by) => Comparison::Scoped {
            by,
            reason,
            certainty,
        },
        None => Comparison::Contradiction { reason, certainty },
    }
}

pub(super) type Side<'a> = (&'a ComparedClaim, &'a StructuredValue);

/// What a claim answers: its subject and property. Without a property the claim type says what is
/// asked. Only claims with equal questions can contradict each other.
pub(super) fn question(
    units: &UnitTable,
    (claim, value): Side<'_>,
) -> (String, Result<String, ClaimType>) {
    let asked = match &value.property {
        Some(property) => Ok(atom_key(units, property)),
        None => Err(claim.ty),
    };
    (atom_key(units, &value.subject), asked)
}

/// A bound is exact about its limit; every other hedge leaves room for the other claim.
fn is_hedged(claim: &StructuredValue) -> bool {
    claim.qualification.iter().any(|h| *h != HedgeKind::Bound)
}

fn difference(rules: &Rules<'_>, (a, left): Side<'_>, (b, right): Side<'_>) -> Option<Difference> {
    let units = rules.units;
    frame_or_period(rules, a, b).or_else(|| {
        (atoms_key(units, &left.scope) != atoms_key(units, &right.scope)
            || atoms_key(units, &left.qualifiers) != atoms_key(units, &right.qualifiers))
        .then_some(Difference::Scope)
    })
}

/// What keeps two claims apart whatever they say, so it applies to free text as well.
pub(super) fn frame_or_period(
    rules: &Rules<'_>,
    a: &ComparedClaim,
    b: &ComparedClaim,
) -> Option<Difference> {
    if different_frames(rules, a, b) {
        Some(Difference::Frame)
    } else if ends_before(a, b) || ends_before(b, a) {
        Some(Difference::Time)
    } else {
        None
    }
}

fn different_frames(rules: &Rules<'_>, a: &ComparedClaim, b: &ComparedClaim) -> bool {
    let confirmed = |claim: &ComparedClaim| {
        !claim.frames.is_empty() && claim.frames.is_subset(rules.confirmed_frames)
    };
    confirmed(a) && confirmed(b) && a.frames.is_disjoint(&b.frames)
}

/// Whether `a` stops holding before `b` starts. A claim without an end stops where a later one
/// starts ("as of 2020", "as of 2025").
fn ends_before(a: &ComparedClaim, b: &ComparedClaim) -> bool {
    match (a.valid_from, a.valid_to, b.valid_from) {
        (_, Some(end), Some(start)) => end < start,
        (Some(earlier), None, Some(later)) => earlier < later,
        _ => false,
    }
}

/// How the values one claim allows lie to those another allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Overlap {
    /// Every value of the first is one of the second.
    Within,
    /// Both can hold: some value satisfies the two, or they speak of different things, such as
    /// orders to different events.
    Partial,
    Apart,
    Unknown,
}

/// Why the two claims cannot both hold; `None` when they can.
fn conflict(units: &UnitTable, a: &StructuredValue, b: &StructuredValue) -> Option<Reason> {
    let (stated, denied) = match (a.polarity, b.polarity) {
        (Polarity::Negated, Polarity::Negated) => {
            let (a, b) = (denied_bound(a)?, denied_bound(b)?);
            return conflict(units, &a, &b);
        }
        (Polarity::Affirmed, Polarity::Affirmed) => {
            return match overlap(units, a, b) {
                Overlap::Apart => Some(Reason::DifferentValues),
                Overlap::Unknown => Some(Reason::Unclear),
                Overlap::Within | Overlap::Partial => None,
            }
        }
        (Polarity::Affirmed, Polarity::Negated) => (a, b),
        (Polarity::Negated, Polarity::Affirmed) => (b, a),
    };
    match overlap(units, stated, denied) {
        Overlap::Within => Some(Reason::OppositeStatements),
        Overlap::Unknown => Some(Reason::Unclear),
        // The denial leaves room for the statement.
        Overlap::Partial | Overlap::Apart => None,
    }
}

/// What a denied bound states: "not below 5" is "at least 5". `None` for any other denial, which
/// rules a value out without naming one.
fn denied_bound(claim: &StructuredValue) -> Option<StructuredValue> {
    let mut bounds = claim.bound_qualifiers.iter();
    let (Some(bound), None) = (bounds.next(), bounds.next()) else {
        return None;
    };
    let opposite = match bound {
        BoundRelation::LessThan => BoundRelation::AtLeast,
        BoundRelation::AtMost => BoundRelation::GreaterThan,
        BoundRelation::GreaterThan => BoundRelation::AtMost,
        BoundRelation::AtLeast => BoundRelation::LessThan,
    };
    Some(StructuredValue {
        polarity: Polarity::Affirmed,
        bound_qualifiers: [opposite].into(),
        ..claim.clone()
    })
}

fn overlap(units: &UnitTable, a: &StructuredValue, b: &StructuredValue) -> Overlap {
    let same = value_key(units, &a.value) == value_key(units, &b.value);
    match (&a.value, &b.value) {
        (Value::Measure(x), Value::Measure(y)) => match spans(units, (a, x), (b, y)) {
            Some((x, y)) => x.overlap(&y),
            None => Overlap::Unknown,
        },
        (Value::Date(x), Value::Date(y)) if y.is_covered_by(x) => Overlap::Within,
        (Value::Date(x), Value::Date(y)) if x.is_covered_by(y) => Overlap::Partial,
        (Value::Date(_), Value::Date(_)) => Overlap::Apart,
        _ if same => Overlap::Within,
        (Value::Term(_), Value::Term(_)) => Overlap::Apart,
        (Value::Order { other: x, .. }, Value::Order { other: y, .. })
            if atom_key(units, x) == atom_key(units, y) =>
        {
            Overlap::Apart
        }
        (Value::Order { .. }, _) | (_, Value::Order { .. }) => Overlap::Partial,
        _ => Overlap::Unknown,
    }
}

/// One end of a [`Span`]: the limit and whether it belongs to the span.
type Limit = (f64, bool);

/// The amounts a measured claim allows, in coherent SI units.
struct Span {
    low: Limit,
    high: Limit,
}

type Measured<'a> = (&'a StructuredValue, &'a Measure);

/// Both spans in one unit. `None` when the amounts are not of one dimension, or a unit is
/// unknown and the other claim does not use the same one.
fn spans(units: &UnitTable, (a, x): Measured<'_>, (b, y): Measured<'_>) -> Option<(Span, Span)> {
    match (units.parse(&x.unit), units.parse(&y.unit)) {
        (Some(p), Some(q)) => p.same_dimension(&q).then(|| {
            (
                Span::of(a, x, |v| p.to_si(v)),
                Span::of(b, y, |v| q.to_si(v)),
            )
        }),
        (None, None) if fold(&x.unit) == fold(&y.unit) => {
            Some((Span::of(a, x, |v| v), Span::of(b, y, |v| v)))
        }
        _ => None,
    }
}

impl Span {
    fn of(claim: &StructuredValue, measure: &Measure, convert: impl Fn(f64) -> f64) -> Self {
        let by = measure.uncertainty.unwrap_or(0.0).abs();
        let mut span = Self {
            low: (convert(measure.value - by), true),
            high: (convert(measure.value + by), true),
        };
        for bound in &claim.bound_qualifiers {
            match bound {
                BoundRelation::LessThan | BoundRelation::AtMost => {
                    span.low = (f64::NEG_INFINITY, false);
                    span.high.1 &= *bound == BoundRelation::AtMost;
                }
                BoundRelation::GreaterThan | BoundRelation::AtLeast => {
                    span.high = (f64::INFINITY, false);
                    span.low.1 &= *bound == BoundRelation::AtLeast;
                }
            }
        }
        span
    }

    fn overlap(&self, other: &Self) -> Overlap {
        if self.is_below(other) || other.is_below(self) {
            Overlap::Apart
        } else if reaches(other.low, self.low, |limit, own| limit < own)
            && reaches(other.high, self.high, |limit, own| limit > own)
        {
            Overlap::Within
        } else {
            Overlap::Partial
        }
    }

    fn is_below(&self, other: &Self) -> bool {
        let ((high, included), (low, also_included)) = (self.high, other.low);
        if same_amount(high, low) {
            !(included && also_included)
        } else {
            high < low
        }
    }
}

/// Whether a limit lies at least as far out as `own`, where `beyond` says what further out is.
fn reaches(limit: Limit, own: Limit, beyond: impl Fn(f64, f64) -> bool) -> bool {
    if same_amount(limit.0, own.0) {
        limit.1 || !own.1
    } else {
        beyond(limit.0, own.0)
    }
}

fn same_amount(a: f64, b: f64) -> bool {
    a == b || UnitTable::same_si_amount(a, b)
}

#[cfg(test)]
#[path = "structured_tests.rs"]
mod structured_tests;
