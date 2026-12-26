use super::super::test_helpers_tests::vocabulary;
use super::*;
use crate::claim::{Measure, PartialDate, Polarity};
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
                [
                    ValidationFailure::Unsupported {
                        part: Part::Value,
                        ..
                    },
                    ..
                ]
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

fn with_value(value: Value) -> StructuredValue {
    StructuredValue::new(Atom::Surface("Apollo 11".into()), None, value)
}

#[test]
fn a_date_must_be_the_same_and_the_digits_of_a_name_count() {
    let landed = with_value(Value::Date(PartialDate {
        year: 1969,
        month: Some(7),
        day: Some(20),
    }));
    let right = "Apollo 11 landed on 20 July 1969.";
    assert_eq!(check(&landed, right, "en"), Ok(()));
    for wrong in [
        "Apollo 11 landed in 1968.",
        "Apollo 11 landed on 21 July 1969.",
        "Apollo 12 landed on 20 July 1969.",
        "Apollo landed on 20 July 1969.",
        "Apollo 11 landed on 20 July 1969 with 3 men.",
    ] {
        assert!(check(&landed, wrong, "en").is_err(), "{wrong}");
    }
}

#[test]
fn a_version_must_be_the_same() {
    let mut claim = with_value(Value::Text("startet schneller".into()));
    claim.subject = Atom::Surface("Der Dienst".into());
    claim.qualifiers = vec![Atom::Version("18.2".into())];
    assert_eq!(
        check(&claim, "The service starts faster in 18.2.", "en"),
        Ok(())
    );
    assert!(check(&claim, "The service starts faster in 18.3.", "en").is_err());
    assert!(check(&claim, "The service starts faster.", "en").is_err());
}

#[test]
fn an_invented_number_is_refused() {
    let text = "The pendulum has a mass of 0.5 kg and a length of 2 m.";
    assert!(check(&mass(0.5), text, "en").is_err());
}

#[test]
fn a_negation_in_the_words_of_the_claim_may_come_back() {
    let mut claim = mass(0.5);
    claim.scope = vec![Atom::Surface("ohne Aufhängung".into())];
    let text = "Without its suspension the pendulum has a mass of 0.5 kg.";
    assert_eq!(check(&claim, text, "en"), Ok(()));
}

#[test]
fn a_dropped_or_added_negation_is_refused_without_a_number_too() {
    let mut claim = with_value(Value::Text("wasserlöslich".into()));
    claim.subject = Atom::Surface("Der Stoff".into());
    let (is, not) = ("The substance is soluble.", "The substance is not soluble.");
    assert_eq!(check(&claim, is, "en"), Ok(()));
    assert!(check(&claim, not, "en").is_err());
    claim.polarity = Polarity::Negated;
    assert_eq!(check(&claim, not, "en"), Ok(()));
    assert!(check(&claim, is, "en").is_err());
}
