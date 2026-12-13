//! Binding, bounds, units and hedges of measured values that the review of the first intake
//! pull request found missing: each test pins one defect.

use crate::claim::ClaimType;
use crate::lang::{BoundRelation, HedgeKind};
use crate::validate::test_helpers_tests::*;
use crate::validate::{Validated, ValidationFailure};

fn run(
    claim: &crate::claim::StructuredValue,
    quote: &str,
    lang: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::MeasuredValue, claim, quote, lang)
}

fn qualified_mass(
    subject: &str,
    value: f64,
    unit: &str,
    bounds: &[BoundRelation],
) -> crate::claim::StructuredValue {
    let mut claim = measured(
        surface(subject),
        Some(surface("mass")),
        measure(value, unit),
    );
    if !bounds.is_empty() {
        claim.qualification.insert(HedgeKind::Bound);
        claim.bound_qualifiers.extend(bounds.iter().copied());
    }
    claim
}

#[test]
fn a_property_occurrence_is_bound_to_the_claimed_subject() {
    let quote = "The cart mass is 2 kg and the pendulum mass is 0.5 kg.";
    let claim = |subject: &str, value: f64| {
        measured(
            surface(subject),
            Some(surface("mass")),
            measure(value, "kg"),
        )
    };
    assert!(run(&claim("cart", 0.5), quote, "en").is_err());
    run(&claim("cart", 2.0), quote, "en").unwrap();
    run(&claim("pendulum", 0.5), quote, "en").unwrap();
    assert!(run(&claim("pendulum", 2.0), quote, "en").is_err());
    let quote = "Der Wagen hat die Masse 2 kg und das Pendel hat die Masse 0,5 kg.";
    let claim = |subject: &str, value: f64| {
        measured(
            surface(subject),
            Some(surface("Masse")),
            measure(value, "kg"),
        )
    };
    assert!(run(&claim("Wagen", 0.5), quote, "de").is_err());
    run(&claim("Wagen", 2.0), quote, "de").unwrap();
    run(&claim("Pendel", 0.5), quote, "de").unwrap();
}

#[test]
fn coordinated_property_occurrences_can_share_one_subject() {
    let mut claim = measured(surface("sample"), Some(surface("mass")), measure(3.0, "kg"));
    claim.qualifiers.push(surface("wet"));
    run(
        &claim,
        "The sample has a mass of 2 kg dry and a mass of 3 kg wet.",
        "en",
    )
    .unwrap();
}

#[test]
fn comma_separated_values_still_bind_to_their_own_subject() {
    let quote = "The cart has a mass of 2 kg, the pendulum has a mass of 0.5 kg.";
    let claim = |subject: &str, value: f64| {
        measured(
            surface(subject),
            Some(surface("mass")),
            measure(value, "kg"),
        )
    };
    run(&claim("cart", 2.0), quote, "en").unwrap();
    run(&claim("pendulum", 0.5), quote, "en").unwrap();
    assert!(run(&claim("cart", 0.5), quote, "en").is_err());
}

#[test]
fn the_direction_of_a_bound_is_part_of_the_claim() {
    let below = "The sample mass is below 5 kg.";
    let above = "The sample mass is above 5 kg.";
    let lower = qualified_mass("sample", 5.0, "kg", &[BoundRelation::LessThan]);
    let greater = qualified_mass("sample", 5.0, "kg", &[BoundRelation::GreaterThan]);
    run(&lower, below, "en").unwrap();
    run(&greater, above, "en").unwrap();
    assert!(run(&lower, above, "en").is_err());
    assert!(run(&greater, below, "en").is_err());
    let at_most = qualified_mass("sample", 5.0, "kg", &[BoundRelation::AtMost]);
    assert!(
        run(&at_most, below, "en").is_err(),
        "strict is not inclusive"
    );
    run(&at_most, "The sample mass is at most 5 kg.", "en").unwrap();
    let unbounded = mass_of("sample", 5.0);
    assert!(run(&unbounded, below, "en").is_err());
    assert!(run(&unbounded, above, "en").is_err());
    let lower = qualified_mass("Probe", 5.0, "kg", &[BoundRelation::LessThan]);
    let mut claim = lower.clone();
    claim.property = Some(surface("Masse"));
    run(&claim, "Die Masse der Probe liegt unter 5 kg.", "de").unwrap();
    assert!(run(&claim, "Die Masse der Probe liegt über 5 kg.", "de").is_err());
}

fn mass_of(subject: &str, value: f64) -> crate::claim::StructuredValue {
    measured(
        surface(subject),
        Some(surface("mass")),
        measure(value, "kg"),
    )
}

#[test]
fn an_unknown_quoted_unit_is_not_a_missing_unit() {
    let claim = measured(surface("distance"), None, measure(0.5, ""));
    let found = run(&claim, "The distance is 0.5 furlong.", "en").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::UnknownUnit(unit)] if unit == "furlong"),
        "{found:?}"
    );
    let claim = measured(surface("Strecke"), None, measure(0.5, ""));
    assert!(run(&claim, "Die Strecke ist 0,5 Furlong lang.", "de").is_err());
    let counted = measured(surface("simulation"), None, measure(12.0, ""));
    run(&counted, "The simulation has 12 steps.", "en").unwrap();
    let counted = measured(surface("Simulation"), None, measure(12.0, ""));
    run(&counted, "Die Simulation umfasst 12 Schritte.", "de").unwrap();
}

#[test]
fn an_overflowing_quoted_number_supports_no_finite_claim() {
    let english = measured(surface("mass"), None, measure(1.5, "kg"));
    assert!(run(&english, "The mass is 1e400 kg.", "en").is_err());
    let german = measured(surface("Masse"), None, measure(1.5, "kg"));
    let found = run(&german, "Die Masse ist 1e400 kg.", "de").unwrap_err();
    assert!(
        found.iter().any(|failure| matches!(
            failure,
            ValidationFailure::Unsupported {
                part: crate::validate::Part::Value,
                ..
            }
        )),
        "overflow should fail on the value, not subject binding: {found:?}"
    );
    let length = measured(surface("length"), None, measure(1.5, "km"));
    assert!(run(&length, "The length is 1e308 km.", "en").is_err());
}

#[test]
fn a_hedge_in_a_following_quoted_sentence_does_not_reach_back() {
    let claim = measured(surface("mass"), None, measure(5.0, "kg"));
    run(
        &claim,
        "\"The mass is 5 kg.\" The length is possibly 2 m.",
        "en",
    )
    .unwrap();
    let claim = measured(surface("Masse"), None, measure(5.0, "kg"));
    run(
        &claim,
        "\u{201e}Die Masse ist 5 kg.\u{201c} Die Länge ist möglicherweise 2 m.",
        "de",
    )
    .unwrap();
}

#[test]
fn the_noun_claims_is_no_reporting_verb() {
    let count = measured(surface("number"), None, measure(5.0, ""));
    run(&count, "The number of claims is 5.", "en").unwrap();
    let mass = measured(surface("mass"), None, measure(5.0, "kg"));
    let found = run(&mass, "The author claims that the mass is 5 kg.", "en").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::HedgeDropped {
                kind: HedgeKind::Reported,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn a_preposition_next_to_a_quantity_is_no_bound() {
    let rate = measured(surface("Rate"), None, measure(5.0, "m/s"));
    run(&rate, "Die Rate ist 5 m/s unter Linux.", "de").unwrap();
    let found = run(&rate, "Die Rate ist unter 5 m/s.", "de").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::HedgeDropped {
                kind: HedgeKind::Bound,
                ..
            }]
        ),
        "{found:?}"
    );
    let rate = measured(surface("rate"), None, measure(5.0, "m/s"));
    run(&rate, "The rate is 5 m/s over time.", "en").unwrap();
    assert!(run(&rate, "The rate is over 5 m/s.", "en").is_err());
}

#[test]
fn a_trailing_bound_belongs_to_the_quantity_before_it() {
    let cart_mass = mass_of("cart", 2.0);
    run(
        &cart_mass,
        "The cart mass is 2 kg and at least 5 kg of cargo is required.",
        "en",
    )
    .unwrap();
    let found = run(&cart_mass, "The cart mass is 2 kg at least.", "en").unwrap_err();
    assert!(matches!(
        &found[..],
        [ValidationFailure::HedgeDropped {
            kind: HedgeKind::Bound,
            ..
        }]
    ));
}
