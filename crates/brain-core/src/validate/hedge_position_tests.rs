//! Hedges that stand outside the clause of the value or are written as a sign, and ranges whose
//! ends are no value.

use crate::claim::{ClaimType, Polarity, StructuredValue};
use crate::lang::{BoundRelation, HedgeKind};
use crate::validate::test_helpers_tests::*;
use crate::validate::{Validated, ValidationFailure};

fn run(quote: &str, language: &str) -> Result<Validated, Vec<ValidationFailure>> {
    run_claim(&mass(5.0), quote, language)
}

fn run_claim(
    claim: &StructuredValue,
    quote: &str,
    language: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::MeasuredValue, claim, quote, language)
}

fn mass(value: f64) -> StructuredValue {
    measured(term("mass"), None, measure(value, "kg"))
}

fn hedged(kind: HedgeKind, bound: Option<BoundRelation>) -> StructuredValue {
    let mut claim = mass(5.0);
    claim.qualification.insert(kind);
    claim.bound_qualifiers.extend(bound);
    claim
}

fn dropped(quote: &str, language: &str) -> HedgeKind {
    match run(quote, language).expect_err(quote).as_slice() {
        [ValidationFailure::HedgeDropped { kind, .. }] => *kind,
        other => panic!("{quote}: {other:?}"),
    }
}

#[test]
fn a_hedge_set_off_by_a_comma_must_be_carried() {
    for (quote, language, kind) in [
        ("Probably, the mass is 5 kg.", "en", HedgeKind::Epistemic),
        ("The mass is 5 kg, probably.", "en", HedgeKind::Epistemic),
        ("In general, the mass is 5 kg.", "en", HedgeKind::Generality),
        (
            "According to Smith, the mass is 5 kg.",
            "en",
            HedgeKind::Reported,
        ),
        (
            "The mass is 5 kg, according to Smith.",
            "en",
            HedgeKind::Reported,
        ),
        (
            "Die Masse beträgt 5 kg, nach Angaben von Smith.",
            "de",
            HedgeKind::Reported,
        ),
    ] {
        assert_eq!(dropped(quote, language), kind, "{quote}");
        run_claim(&hedged(kind, None), quote, language).unwrap();
    }
}

#[test]
fn a_hedge_of_another_statement_does_not_reach_over_the_comma() {
    for quote in [
        "It is probably cold, the mass is 5 kg.",
        "Smith slept. According to Jones it rained. The mass is 5 kg.",
        "Probably, it rained, the mass is 5 kg.",
    ] {
        run(quote, "en").unwrap_or_else(|failures| panic!("{quote}: {failures:?}"));
    }
}

#[test]
fn may_hedges_as_a_verb_and_not_as_a_month() {
    assert_eq!(dropped("The mass may be 5 kg.", "en"), HedgeKind::Epistemic);
    run("The mass was 5 kg in May 2020.", "en").unwrap();
    run("Last May the mass was 5 kg.", "en").unwrap();
    run("The mass was 5 kg in MAY 2020.", "en").unwrap();
    assert_eq!(dropped("The mass MAY be 5 kg.", "en"), HedgeKind::Epistemic);
}

#[test]
fn mightnt_negates_and_hedges() {
    let quote = "The mass mightn't be 5 kg.";
    let mut claim = mass(5.0);
    claim.polarity = Polarity::Negated;
    assert!(run_claim(&claim, quote, "en").is_err(), "the doubt is lost");
    claim.qualification.insert(HedgeKind::Epistemic);
    run_claim(&claim, quote, "en").unwrap();
}

#[test]
fn a_comparison_sign_before_the_value_is_a_bound_or_an_approximation() {
    use BoundRelation::*;
    for (sign, bound) in [
        ("<", Some(LessThan)),
        ("<=", Some(AtMost)),
        ("≤", Some(AtMost)),
        (">", Some(GreaterThan)),
        (">=", Some(AtLeast)),
        ("≥", Some(AtLeast)),
        ("~", None),
        ("≈", None),
    ] {
        let kind = bound.map_or(HedgeKind::Approximation, |_| HedgeKind::Bound);
        let quote = format!("The mass is {sign} 5 kg.");
        assert_eq!(dropped(&quote, "en"), kind, "{quote}");
        run_claim(&hedged(kind, bound), &quote, "en").unwrap();
    }
    let below = hedged(HedgeKind::Bound, Some(LessThan));
    assert!(run_claim(&below, "The mass is > 5 kg.", "en").is_err());
    for quote in ["mass -> 5 kg", "mass => 5 kg", "a mass of~5 kg"] {
        run(quote, "en").unwrap_or_else(|failures| panic!("{quote}: {failures:?}"));
    }
}

#[test]
fn an_end_of_a_range_is_not_the_value() {
    for range in ["3–5 kg", "3 - 5 kg", "5 kg – 7 kg", "3 kg – 5 kg"] {
        let found = run(&format!("The mass is {range}."), "en").unwrap_err();
        assert!(
            matches!(&found[..], [ValidationFailure::ValueMismatch { found, .. }] if found[0] == range),
            "{range}: {found:?}"
        );
    }
    assert!(run("The mass is 5–7 kg.", "en").is_err());
    run("The mass is 5 kg - as expected.", "en").unwrap();
    run("The mass is 5 kg – 20% of the total.", "en").unwrap();
    assert!(run("The mass is 5 kg – 7000 g.", "en").is_err());
}
