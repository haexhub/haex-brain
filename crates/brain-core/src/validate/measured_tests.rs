use crate::claim::{ClaimType, Measure};
use crate::lang::{BoundRelation, HedgeKind};
use crate::validate::test_helpers_tests::*;
use crate::validate::{Part, Validated, ValidationFailure, ValidationFlag};

const DE: &str = "Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt.";
const EN: &str = "A mathematical pendulum of length l = 1.00 m and mass m = 0.50 kg is released in a gravitational field with g = 9.81 m/s².";

fn mass(value: f64, unit: &str) -> crate::claim::StructuredValue {
    measured(surface("Pendel"), Some(term("mass")), measure(value, unit))
}

fn run(
    claim: &crate::claim::StructuredValue,
    quote: &str,
    lang: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::MeasuredValue, claim, quote, lang)
}

#[test]
fn a_value_bound_to_subject_and_property_is_accepted_in_both_languages() {
    run(&mass(0.5, "kg"), DE, "de").unwrap();
    let claim = measured(surface("pendulum"), Some(term("mass")), measure(0.5, "kg"));
    run(&claim, EN, "en").unwrap();
}

#[test]
fn the_same_amount_in_another_unit_is_the_same_value() {
    run(&mass(500.0, "g"), DE, "de").unwrap();
    let length = measured(
        surface("Pendel"),
        Some(surface("Länge")),
        measure(100.0, "cm"),
    );
    run(&length, DE, "de").unwrap();
    let acceleration = measured(
        surface("Pendel"),
        Some(surface("g")),
        measure(981.0, "cm/s²"),
    );
    run(&acceleration, DE, "de").unwrap();
}

#[test]
fn a_different_value_is_not_supported() {
    let found = run(&mass(0.6, "kg"), DE, "de").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::ValueMismatch { .. }]),
        "{found:?}"
    );
    let found = run(&mass(0.5, "g"), DE, "de").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::ValueMismatch { .. }]),
        "{found:?}"
    );
}

#[test]
fn a_unit_of_another_dimension_is_a_unit_mismatch() {
    let found = run(&mass(0.5, "m"), DE, "de").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::UnitMismatch { claimed, .. }] if claimed == "m"),
        "{found:?}"
    );
    let found = run(&mass(0.5, ""), DE, "de").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::UnitMismatch { .. }]),
        "{found:?}"
    );
}

#[test]
fn an_unknown_unit_symbol_is_a_failure() {
    let found = run(&mass(0.5, "furlong"), DE, "de").unwrap_err();
    assert_eq!(
        found,
        vec![ValidationFailure::UnknownUnit("furlong".into())]
    );
}

#[test]
fn a_value_that_belongs_to_another_property_is_not_bound() {
    // 0,50 kg is the mass, 1,00 m the length, 9,81 m/s² the acceleration: each value belongs to
    // the property it stands next to, however well its unit and number are found in the quote.
    let swapped = [
        measured(
            surface("Pendel"),
            Some(surface("Länge")),
            measure(0.5, "kg"),
        ),
        measured(surface("Pendel"), Some(term("mass")), measure(1.0, "m")),
        measured(surface("Pendel"), Some(term("mass")), measure(9.81, "m/s²")),
        measured(
            surface("Pendel"),
            Some(surface("Länge")),
            measure(9.81, "m/s²"),
        ),
    ];
    for claim in &swapped {
        let found = run(claim, DE, "de").unwrap_err();
        assert!(
            matches!(
                &found[..],
                [ValidationFailure::NotBound {
                    part: Part::Property,
                    ..
                }]
            ),
            "{claim:?}: {found:?}"
        );
    }
}

#[test]
fn the_value_must_be_in_the_clause_of_the_subject() {
    let quote = "The mass of the cart is 2 kg, the mass of the pendulum is 0.5 kg.";
    let right = measured(surface("pendulum"), Some(term("mass")), measure(0.5, "kg"));
    run(&right, quote, "en").unwrap();
    let wrong = measured(surface("cart"), Some(term("mass")), measure(0.5, "kg"));
    let found = run(&wrong, quote, "en").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::NotBound { .. }]),
        "{found:?}"
    );
    let cart = measured(surface("cart"), Some(term("mass")), measure(2.0, "kg"));
    run(&cart, quote, "en").unwrap();
}

#[test]
fn subject_and_property_must_occur_in_the_quote() {
    let claim = measured(
        surface("Doppelpendel"),
        Some(term("mass")),
        measure(0.5, "kg"),
    );
    let found = run(&claim, DE, "de").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Subject,
                ..
            }]
        ),
        "{found:?}"
    );
    let claim = measured(
        surface("Pendel"),
        Some(term("pressure")),
        measure(0.5, "kg"),
    );
    let found = run(&claim, DE, "de").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Property,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn without_a_property_the_subject_is_the_measured_quantity() {
    let quote = "Die Schrittweite beträgt 0,01 s, die Simulation umfasst 1.000 Schritte.";
    let claim = measured(surface("Schrittweite"), None, measure(0.01, "s"));
    run(&claim, quote, "de").unwrap();
    let claim = measured(
        surface("Simulation"),
        Some(surface("Schritte")),
        measure(1000.0, ""),
    );
    run(&claim, quote, "de").unwrap();
    let wrong = measured(
        surface("Simulation"),
        Some(surface("Schritte")),
        measure(0.01, "s"),
    );
    assert!(run(&wrong, quote, "de").is_err());
}

#[test]
fn a_scope_must_be_found_in_the_clause_of_the_value() {
    let quote = "The boiling point of water is 100 °C at a pressure of 1 atm.";
    let mut claim = measured(
        surface("water"),
        Some(surface("boiling point")),
        measure(100.0, "°C"),
    );
    claim
        .scope
        .push(crate::claim::Atom::Measure(measure(1.0, "atm")));
    run(&claim, quote, "en").unwrap();

    let mut wrong = claim.clone();
    wrong.scope = vec![crate::claim::Atom::Measure(measure(2.0, "atm"))];
    let found = run(&wrong, quote, "en").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Scope,
                ..
            }]
        ),
        "{found:?}"
    );

    let mut elsewhere = claim.clone();
    elsewhere.scope = vec![surface("at sea level")];
    let found = run(&elsewhere, quote, "en").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Scope,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn a_qualifier_must_be_supported_as_well() {
    let quote = "Bei kleinen Auslenkungen beträgt die Periode 2,01 s.";
    let mut claim = measured(surface("Periode"), None, measure(2.01, "s"));
    claim.qualifiers.push(surface("kleinen Auslenkungen"));
    run(&claim, quote, "de").unwrap();
    claim.qualifiers.push(surface("großen Auslenkungen"));
    let found = run(&claim, quote, "de").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Qualifier,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn an_uncertainty_must_be_stated_by_the_quote_and_kept_by_the_claim() {
    let quote = "The mass is m = 1.50 ± 0.02 kg.";
    let with = Measure {
        uncertainty: Some(0.02),
        ..measure(1.5, "kg")
    };
    run(&measured(term("mass"), None, with.clone()), quote, "en").unwrap();

    let found = run(
        &measured(term("mass"), None, measure(1.5, "kg")),
        quote,
        "en",
    )
    .unwrap_err();
    assert_eq!(found, vec![ValidationFailure::UncertaintyDropped]);

    let other = Measure {
        uncertainty: Some(0.05),
        ..with
    };
    let found = run(&measured(term("mass"), None, other), quote, "en").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::ValueMismatch { .. }]),
        "{found:?}"
    );

    let found = run(
        &measured(
            term("mass"),
            None,
            Measure {
                uncertainty: Some(0.02),
                ..measure(1.5, "kg")
            },
        ),
        "The mass is m = 1.50 kg.",
        "en",
    )
    .unwrap_err();
    assert_eq!(found, vec![ValidationFailure::UncertaintyUnsupported]);
}

#[test]
fn a_value_without_uncertainty_passes_with_a_flag() {
    let result = run(&mass(0.5, "kg"), DE, "de").unwrap();
    assert!(result.flags.contains(&ValidationFlag::NoUncertainty));
}

#[test]
fn an_approximation_in_the_quote_must_be_carried_by_the_claim() {
    let quote = "Nach 1.000 Schritten weicht die Energie beim Euler-Verfahren um etwa 4,2 Prozent vom Startwert ab.";
    let mut claim = measured(
        surface("Euler-Verfahren"),
        Some(term("energy")),
        measure(4.2, "%"),
    );
    let found = run(&claim, quote, "de").unwrap_err();
    assert_eq!(
        found,
        vec![ValidationFailure::HedgeDropped {
            cue: "etwa".into(),
            kind: HedgeKind::Approximation
        }]
    );
    claim.qualification.insert(HedgeKind::Approximation);
    run(&claim, quote, "de").unwrap();
}

#[test]
fn a_bound_is_not_a_value() {
    let quote = "Beim Verlet-Verfahren liegt die Abweichung unter 0,01 Prozent.";
    let mut claim = measured(
        surface("Verlet-Verfahren"),
        Some(surface("Abweichung")),
        measure(0.01, "%"),
    );
    let found = run(&claim, quote, "de").unwrap_err();
    assert_eq!(
        found,
        vec![ValidationFailure::HedgeDropped {
            cue: "unter".into(),
            kind: HedgeKind::Bound
        }]
    );
    claim.qualification.insert(HedgeKind::Bound);
    claim.bound_qualifiers.insert(BoundRelation::LessThan);
    run(&claim, quote, "de").unwrap();

    let en = "For the Verlet method the deviation stays below 0.01 percent.";
    let mut claim = measured(
        surface("Verlet method"),
        Some(surface("deviation")),
        measure(0.01, "%"),
    );
    assert!(run(&claim, en, "en").is_err());
    claim.qualification.insert(HedgeKind::Bound);
    claim.bound_qualifiers.insert(BoundRelation::LessThan);
    run(&claim, en, "en").unwrap();
}

#[test]
fn an_approximation_word_far_from_the_value_does_not_qualify_it() {
    let quote = "Über das Pendel gibt es einen Bericht, die Masse beträgt 0,50 kg.";
    let claim = measured(surface("Masse"), None, measure(0.5, "kg"));
    run(&claim, quote, "de").unwrap();
}

#[test]
fn german_and_english_numbers_are_read_by_the_language_of_the_quote() {
    let claim = measured(surface("Zahl"), None, measure(1.234, ""));
    run(&claim, "Die Zahl ist 1,234", "de").unwrap();
    assert!(run(&claim, "Die Zahl ist 1.234", "de").is_err());
    let claim = measured(surface("count"), None, measure(1234.0, ""));
    run(&claim, "The count is 1,234", "en").unwrap();
}

#[test]
fn the_fixture_quotes_of_both_languages_bind_their_values() {
    let de = "Mittelwert: 40,37 s, daraus folgt eine Schwingungsdauer von 2,02 s.";
    let claim = measured(surface("Schwingungsdauer"), None, measure(2.02, "s"));
    run(&claim, de, "de").unwrap();
    let wrong = measured(surface("Schwingungsdauer"), None, measure(40.37, "s"));
    assert!(run(&wrong, de, "de").is_err());
    let claim = measured(surface("Mittelwert"), None, measure(40.37, "s"));
    run(&claim, de, "de").unwrap();

    let en = "Mean: 40.37 s, which gives a period of 2.02 s.";
    let claim = measured(surface("period"), None, measure(2.02, "s"));
    run(&claim, en, "en").unwrap();
    let swapped = measured(surface("period"), None, measure(40.37, "s"));
    assert!(run(&swapped, en, "en").is_err());
}
