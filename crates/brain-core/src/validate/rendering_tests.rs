use super::super::test_helpers_tests::vocabulary;
use super::*;
use crate::claim::{Measure, Polarity};
use crate::lang::HedgeKind;

fn mass(value: f64) -> StructuredValue {
    StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Term("mass".into())),
        Value::Measure(Measure {
            value,
            unit: "kg".into(),
            uncertainty: None,
        }),
    )
}

fn check(
    claim: &StructuredValue,
    text: &str,
    language: &str,
) -> Result<(), Vec<ValidationFailure>> {
    check_rendering(vocabulary(), claim, text, language)
}

#[test]
fn a_wording_in_another_language_passes_with_the_same_number() {
    assert_eq!(
        check(&mass(0.5), "Die Masse des Pendels beträgt 0,5 kg.", "de"),
        Ok(())
    );
    assert_eq!(
        check(&mass(0.5), "The pendulum has a mass of 0.5 kg.", "en"),
        Ok(())
    );
}

#[test]
fn another_or_a_missing_number_is_refused() {
    for text in [
        "The pendulum has a mass of 5 kg.",
        "The pendulum is light.",
        "",
    ] {
        assert!(
            matches!(
                check(&mass(0.5), text, "en").unwrap_err()[..],
                [ValidationFailure::Unsupported {
                    part: Part::Value,
                    ..
                }]
            ),
            "{text:?}"
        );
    }
    let mut at = mass(0.5);
    at.qualifiers = vec![Atom::Measure(Measure {
        value: 20.0,
        unit: "m".into(),
        uncertainty: None,
    })];
    assert!(matches!(
        check(&at, "The pendulum has a mass of 0.5 kg.", "en").unwrap_err()[..],
        [ValidationFailure::Unsupported {
            part: Part::Qualifier,
            ..
        }]
    ));
}

#[test]
fn negation_and_reservations_must_match() {
    let negated = StructuredValue {
        polarity: Polarity::Negated,
        ..mass(0.5)
    };
    let not = "The mass of the pendulum is not 0.5 kg.";
    let is = "The mass of the pendulum is 0.5 kg.";
    assert_eq!(check(&negated, not, "en"), Ok(()));
    assert_eq!(
        check(&negated, is, "en"),
        Err(vec![ValidationFailure::NegationUnsupported])
    );
    assert!(matches!(
        check(&mass(0.5), not, "en").unwrap_err()[..],
        [ValidationFailure::NegationDropped { .. }]
    ));
    let about = "The mass of the pendulum is about 0.5 kg.";
    assert!(matches!(
        check(&mass(0.5), about, "en").unwrap_err()[..],
        [ValidationFailure::HedgeDropped { .. }]
    ));
    let mut hedged = mass(0.5);
    hedged.qualification.insert(HedgeKind::Approximation);
    assert_eq!(check(&hedged, about, "en"), Ok(()));
    assert!(check(&hedged, is, "en").is_err());
}

#[test]
fn an_unknown_language_is_refused() {
    assert!(check(&mass(0.5), "0.5 kg", "xx").is_err());
}
