use std::collections::BTreeSet;

use super::super::test_helpers_tests::*;
use super::super::{Certainty, ComparedClaim, Comparison, Difference, Reason};
use super::compare;
use crate::claim::{
    Atom, ClaimKind, ClaimType, Measure, OrderRelation, PartialDate, Polarity, Value,
};
use crate::lang::{BoundRelation, HedgeKind};

const DIFFERENT: Comparison = Comparison::Contradiction {
    reason: Reason::DifferentValues,
    certainty: Certainty::Confirmed,
};
const OPPOSITE: Comparison = Comparison::Contradiction {
    reason: Reason::OppositeStatements,
    certainty: Certainty::Confirmed,
};
const UNCLEAR: Comparison = Comparison::Contradiction {
    reason: Reason::Unclear,
    certainty: Certainty::Possible,
};

/// Compares both ways round: the order of the claims never matters.
fn check(a: &ComparedClaim, b: &ComparedClaim) -> Comparison {
    let none = BTreeSet::new();
    let result = compare(&rules(&none), a, b);
    assert_eq!(result, compare(&rules(&none), b, a));
    result
}

fn scoped(by: Difference) -> Comparison {
    Comparison::Scoped {
        by,
        reason: Reason::DifferentValues,
        certainty: Certainty::Confirmed,
    }
}

fn negated(claim: ComparedClaim) -> ComparedClaim {
    edit(claim, |v| v.polarity = Polarity::Negated)
}

fn bounded(n: u128, value: f64, bound: BoundRelation) -> ComparedClaim {
    edit(celsius(n, value), |v| {
        v.bound_qualifiers.insert(bound);
        v.qualification.insert(HedgeKind::Bound);
    })
}

fn date(year: i32, month: Option<u8>) -> Value {
    Value::Date(PartialDate {
        year,
        month,
        day: None,
    })
}

#[test]
fn different_values_of_the_same_subject_property_and_scope_contradict() {
    assert_eq!(check(&celsius(1, 100.0), &celsius(2, 90.0)), DIFFERENT);
    let term = |n, t: &str| boiling(n, Value::Term(t.into()));
    assert_eq!(check(&term(1, "blue"), &term(2, "red")), DIFFERENT);
    assert_eq!(
        check(&term(1, "blue"), &term(2, "blue")),
        Comparison::Compatible
    );
}

#[test]
fn the_same_value_in_another_unit_is_no_contradiction() {
    let kelvin = boiling(2, measure(373.15, "K"));
    assert_eq!(check(&celsius(1, 100.0), &kelvin), Comparison::Compatible);
    let other = boiling(3, measure(100.0, "K"));
    assert_eq!(check(&celsius(1, 100.0), &other), DIFFERENT);
}

#[test]
fn another_subject_or_property_is_unrelated() {
    let base = celsius(1, 100.0);
    let subject = edit(celsius(2, 78.0), |v| {
        v.subject = Atom::Surface("Ethanol".into())
    });
    let property = edit(celsius(2, 0.0), |v| {
        v.property = Some(Atom::Surface("Schmelzpunkt".into()))
    });
    assert_eq!(check(&base, &subject), Comparison::Unrelated);
    assert_eq!(check(&base, &property), Comparison::Unrelated);
}

#[test]
fn without_a_property_only_claims_of_one_type_answer_the_same_question() {
    let bare = |n, ty| ComparedClaim {
        ty,
        ..edit(boiling(n, Value::Term("blue".into())), |v| {
            v.property = None
        })
    };
    let mut other = bare(2, ClaimType::Definition);
    other.value.as_mut().unwrap().value = Value::Term("red".into());
    assert_eq!(
        check(&bare(1, ClaimType::Event), &other),
        Comparison::Unrelated
    );
    assert_eq!(check(&bare(1, ClaimType::Definition), &other), DIFFERENT);
}

#[test]
fn overlapping_uncertainties_and_bounds_are_compatible() {
    let give_or_take = |n, value, by| {
        boiling(
            n,
            Value::Measure(Measure {
                value,
                unit: "°C".into(),
                uncertainty: Some(by),
            }),
        )
    };
    assert_eq!(
        check(&give_or_take(1, 100.0, 0.5), &give_or_take(2, 100.8, 0.5)),
        Comparison::Compatible
    );
    assert_eq!(
        check(&give_or_take(1, 100.0, 0.5), &give_or_take(2, 102.0, 0.5)),
        DIFFERENT
    );
    let below = bounded(1, 100.0, BoundRelation::LessThan);
    assert_eq!(check(&below, &celsius(2, 90.0)), Comparison::Compatible);
    assert_eq!(check(&below, &celsius(2, 100.0)), DIFFERENT);
    let at_most = bounded(1, 100.0, BoundRelation::AtMost);
    assert_eq!(check(&at_most, &celsius(2, 100.0)), Comparison::Compatible);
    assert_eq!(
        check(&at_most, &bounded(2, 100.0, BoundRelation::GreaterThan)),
        DIFFERENT
    );
    assert_eq!(
        check(&at_most, &bounded(2, 50.0, BoundRelation::AtLeast)),
        Comparison::Compatible
    );
}

#[test]
fn a_denial_contradicts_only_what_it_denies() {
    assert_eq!(
        check(&celsius(1, 100.0), &negated(celsius(2, 100.0))),
        OPPOSITE
    );
    assert_eq!(
        check(&celsius(1, 100.0), &negated(celsius(2, 90.0))),
        Comparison::Compatible
    );
    assert_eq!(
        check(&negated(celsius(1, 100.0)), &negated(celsius(2, 90.0))),
        Comparison::Compatible
    );
    // "not below 50" denies 40 and leaves 60 alone.
    let not_below = negated(bounded(1, 50.0, BoundRelation::LessThan));
    assert_eq!(check(&not_below, &celsius(2, 40.0)), OPPOSITE);
    assert_eq!(check(&not_below, &celsius(2, 60.0)), Comparison::Compatible);
}

#[test]
fn a_denial_that_leaves_room_for_the_statement_is_compatible() {
    let at_least = |n, value| bounded(n, value, BoundRelation::AtLeast);
    assert_eq!(
        check(&at_least(1, 5.0), &negated(celsius(2, 10.0))),
        Comparison::Compatible
    );
    assert_eq!(
        check(
            &at_least(1, 30.0),
            &negated(bounded(2, 40.0, BoundRelation::LessThan))
        ),
        Comparison::Compatible
    );
    assert_eq!(
        check(
            &boiling(1, date(1969, None)),
            &negated(boiling(2, date(1969, Some(7))))
        ),
        Comparison::Compatible
    );
}

#[test]
fn two_denied_bounds_contradict_when_they_leave_no_value() {
    let not = |n, value, bound| negated(bounded(n, value, bound));
    let not_below = not(1, 100.0, BoundRelation::LessThan);
    assert_eq!(
        check(&not_below, &not(2, 100.0, BoundRelation::AtLeast)),
        DIFFERENT
    );
    // "Not below 100" and "not above 100" leave exactly 100.
    assert_eq!(
        check(&not_below, &not(2, 100.0, BoundRelation::GreaterThan)),
        Comparison::Compatible
    );
    assert_eq!(
        check(&not_below, &negated(celsius(2, 100.0))),
        Comparison::Compatible
    );
}

#[test]
fn a_denial_in_other_words_is_only_possibly_in_conflict() {
    let text = |n, t: &str| boiling(n, Value::Text(t.into()));
    assert_eq!(
        check(&text(1, "very high"), &negated(text(2, "sehr hoch"))),
        UNCLEAR
    );
}

#[test]
fn a_coarse_date_agrees_with_a_finer_one() {
    let on = |n, value| boiling(n, value);
    assert_eq!(
        check(&on(1, date(1969, None)), &on(2, date(1969, Some(7)))),
        Comparison::Compatible
    );
    assert_eq!(
        check(&on(1, date(1969, Some(7))), &on(2, date(1969, Some(8)))),
        DIFFERENT
    );
}

#[test]
fn opposite_orders_contradict_and_orders_to_other_events_do_not() {
    let order = |n, relation, other: &str| {
        boiling(
            n,
            Value::Order {
                relation,
                other: Atom::Surface(other.into()),
            },
        )
    };
    let before = order(1, OrderRelation::Before, "A");
    assert_eq!(
        check(&before, &order(2, OrderRelation::After, "A")),
        DIFFERENT
    );
    assert_eq!(
        check(&before, &order(2, OrderRelation::After, "B")),
        Comparison::Compatible
    );
    assert_eq!(
        check(&before, &negated(order(2, OrderRelation::Before, "B"))),
        Comparison::Compatible
    );
    assert_eq!(
        check(&before, &boiling(2, date(1969, None))),
        Comparison::Compatible
    );
}

#[test]
fn values_code_cannot_compare_are_only_possibly_in_conflict() {
    let text = |n, t: &str| boiling(n, Value::Text(t.into()));
    assert_eq!(check(&text(1, "sehr hoch"), &text(2, "very high")), UNCLEAR);
    assert_eq!(
        check(&text(1, "Sehr  hoch"), &text(2, "sehr hoch")),
        Comparison::Compatible
    );
    assert_eq!(
        check(&celsius(1, 100.0), &boiling(2, measure(5.0, "kg"))),
        UNCLEAR
    );
    assert_eq!(check(&celsius(1, 100.0), &text(2, "hoch")), UNCLEAR);
    // An unknown unit is compared only with itself.
    let foo = |n, v| boiling(n, measure(v, "foo"));
    assert_eq!(check(&foo(1, 1.0), &foo(2, 2.0)), DIFFERENT);
    let spelled = boiling(2, measure(1.0, " FOO "));
    assert_eq!(check(&foo(1, 1.0), &spelled), Comparison::Compatible);
    assert_eq!(check(&foo(1, 1.0), &celsius(2, 1.0)), UNCLEAR);
}

#[test]
fn a_hedged_claim_is_only_possibly_in_conflict() {
    let about = edit(celsius(2, 90.0), |v| {
        v.qualification.insert(HedgeKind::Approximation);
    });
    assert_eq!(
        check(&celsius(1, 100.0), &about),
        Comparison::Contradiction {
            reason: Reason::DifferentValues,
            certainty: Certainty::Possible,
        }
    );
}

#[test]
fn another_scope_or_qualifier_is_a_scoped_claim() {
    let at_pressure = |n, value, atm| {
        edit(celsius(n, value), |v| {
            v.scope.push(Atom::Measure(Measure {
                value: atm,
                unit: "bar".into(),
                uncertainty: None,
            }))
        })
    };
    assert_eq!(
        check(&at_pressure(1, 100.0, 1.0), &at_pressure(2, 81.0, 0.5)),
        scoped(Difference::Scope)
    );
    assert_eq!(
        check(&at_pressure(1, 100.0, 1.0), &at_pressure(2, 81.0, 1.0)),
        DIFFERENT
    );
    let version = edit(celsius(2, 90.0), |v| {
        v.qualifiers.push(Atom::Version("2.0".into()))
    });
    assert_eq!(
        check(&celsius(1, 100.0), &version),
        scoped(Difference::Scope)
    );
}

#[test]
fn another_period_is_a_scoped_claim() {
    let during = |n, value, from: Option<i64>, to: Option<i64>| ComparedClaim {
        valid_from: from.map(at),
        valid_to: to.map(at),
        ..celsius(n, value)
    };
    let old = during(1, 100.0, Some(0), Some(10));
    assert_eq!(
        check(&old, &during(2, 90.0, Some(11), None)),
        scoped(Difference::Time)
    );
    assert_eq!(check(&old, &during(2, 90.0, Some(5), Some(20))), DIFFERENT);
    // "As of 2020" and "as of 2025": the later start ends the earlier statement.
    let as_of = |n, value, from| during(n, value, Some(from), None);
    assert_eq!(
        check(&as_of(1, 100.0, 2020), &as_of(2, 90.0, 2025)),
        scoped(Difference::Time)
    );
    assert_eq!(
        check(&as_of(1, 100.0, 2020), &as_of(2, 90.0, 2020)),
        DIFFERENT
    );
    // A claim without a period holds always, so nothing separates it.
    assert_eq!(check(&old, &celsius(2, 90.0)), DIFFERENT);
}

#[test]
fn only_confirmed_frames_keep_claims_apart() {
    let framed = |n, value, ids: &[u128]| ComparedClaim {
        frames: frames(ids),
        ..celsius(n, value)
    };
    let (a, b) = (framed(1, 180.0, &[10]), framed(2, 170.0, &[20]));
    let judge = |a: &ComparedClaim, b: &ComparedClaim, confirmed: &[u128]| {
        compare(&rules(&frames(confirmed)), a, b)
    };
    assert_eq!(judge(&a, &b, &[]), DIFFERENT);
    assert_eq!(judge(&a, &b, &[10]), DIFFERENT);
    assert_eq!(judge(&a, &b, &[10, 20]), scoped(Difference::Frame));
    // One shared frame, or a claim that holds in every frame, leaves them comparable.
    assert_eq!(
        judge(&a, &framed(2, 170.0, &[10, 20]), &[10, 20]),
        DIFFERENT
    );
    assert_eq!(judge(&a, &celsius(2, 170.0), &[10, 20]), DIFFERENT);
}

#[test]
fn same_values_in_different_frames_or_periods_are_no_disagreement() {
    let a = ComparedClaim {
        frames: frames(&[10]),
        valid_from: Some(at(0)),
        ..celsius(1, 100.0)
    };
    let b = ComparedClaim {
        frames: frames(&[20]),
        valid_from: Some(at(9)),
        ..celsius(2, 100.0)
    };
    assert_eq!(check(&a, &b), Comparison::Compatible);
}

#[test]
fn positions_are_never_compared() {
    let opinion = ComparedClaim {
        kind: ClaimKind::Position,
        ty: ClaimType::Opinion,
        ..celsius(2, 90.0)
    };
    assert_eq!(check(&celsius(1, 100.0), &opinion), Comparison::Unrelated);
    assert_eq!(
        check(&celsius(1, 100.0), &free_text(2, ClaimType::MeasuredValue)),
        Comparison::Unrelated
    );
}
