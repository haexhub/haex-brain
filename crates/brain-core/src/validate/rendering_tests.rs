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
fn a_negation_in_the_value_comes_back_and_no_other() {
    let mut claim = with_value(Value::Text("löst sich nicht".into()));
    claim.subject = Atom::Surface("Der Stoff".into());
    let not = "The substance does not dissolve.";
    assert_eq!(check(&claim, not, "en"), Ok(()));
    for wrong in [
        "The substance dissolves.",
        "The substance does not dissolve and is not light.",
    ] {
        assert!(check(&claim, wrong, "en").is_err(), "{wrong}");
    }
    claim.polarity = Polarity::Negated;
    assert!(check(&claim, not, "en").is_err(), "one negation of two");
}

/// Both wordings have one negation, and only a person sees what it negates.
#[test]
fn a_claim_with_a_negation_in_a_name_or_condition_gets_no_wording() {
    let mut claim = mass(0.5);
    claim.scope = vec![Atom::Surface("ohne Aufhängung".into())];
    for text in [
        "Without its suspension the pendulum has a mass of 0.5 kg.",
        "With its suspension the pendulum does not have a mass of 0.5 kg.",
    ] {
        assert!(check(&claim, text, "en").is_err(), "{text}");
    }
}

#[test]
fn a_bound_in_the_words_of_the_claim_allows_no_other_bound() {
    let mut claim = mass(0.5);
    claim.scope = vec![Atom::Surface("ab mindestens 20 m Höhe".into())];
    let text = "At a height of at least 20 m the pendulum has a mass of 0.5 kg.";
    assert_eq!(check(&claim, text, "en"), Ok(()));
    let wrong = "At a height of at least 20 m the pendulum has a mass of at most 0.5 kg.";
    assert!(check(&claim, wrong, "en").is_err());
}

#[test]
fn a_reservation_in_the_words_of_the_claim_allows_no_other() {
    let mut claim = mass(0.5);
    claim.scope = vec![Atom::Surface("bei etwa 20 m Höhe".into())];
    let text = "At about 20 m height the pendulum has a mass of 0.5 kg.";
    assert_eq!(check(&claim, text, "en"), Ok(()));
    for wrong in [
        "At about 20 m height the pendulum has a mass of about 0.5 kg.",
        "At about 20 m height the pendulum probably has a mass of 0.5 kg.",
        "At 20 m height the pendulum has a mass of 0.5 kg.",
    ] {
        assert!(check(&claim, wrong, "en").is_err(), "{wrong}");
    }
}

#[test]
fn a_date_is_neither_finer_nor_coarser_than_that_of_the_claim() {
    let year = with_value(Value::Date(PartialDate {
        year: 1969,
        month: None,
        day: None,
    }));
    assert_eq!(check(&year, "Apollo 11 landed in 1969.", "en"), Ok(()));
    for wrong in [
        "Apollo 11 landed on 20 July 1969.",
        "Apollo 11 landed in July 1969.",
    ] {
        assert!(check(&year, wrong, "en").is_err(), "{wrong}");
    }
}

#[test]
fn a_number_of_a_name_is_not_that_of_a_date_or_measure() {
    let mut landed = with_value(Value::Date(PartialDate {
        year: 1969,
        month: Some(7),
        day: Some(20),
    }));
    landed.subject = Atom::Surface("Apollo 20".into());
    let right = "Apollo 20 landed on 20 July 1969.";
    assert_eq!(check(&landed, right, "en"), Ok(()));
    for wrong in [
        "Apollo landed on 20 July 1969.",
        "Apollo landed on 20 July 1969, on 20 July 1969.",
    ] {
        assert!(check(&landed, wrong, "en").is_err(), "{wrong}");
    }

    let mut weighed = mass(0.5);
    weighed.subject = Atom::Surface("0,5 kg Pendel".into());
    let right = "The 0.5 kg pendulum has a mass of 0.5 kg.";
    assert_eq!(check(&weighed, right, "en"), Ok(()));
    assert!(check(&weighed, "The pendulum has a mass of 0.5 kg.", "en").is_err());
}

#[test]
fn numbers_in_text_are_compared_whole_and_with_their_units() {
    let says = |text: &str| {
        let mut claim = with_value(Value::Text(text.into()));
        claim.subject = Atom::Surface("Der Versuch".into());
        claim
    };
    for (own, right, wrong) in [
        ("x = 0,5", "x = 0.5", "x = 5.0"),
        ("x = 0.5", "x = 0.5", "x = 0.05"),
        ("x = 1000", "x = 1,000", "x = 1.000"),
        ("x = -5", "x = -5", "x = 5"),
        ("5 kg zugeben", "Add 5 kg", "Add 5 m"),
        ("5 kg zugeben", "Add 5000 g", "Add 5"),
        ("5 Tropfen zugeben", "Add 5 drops", "Add 6 drops"),
        ("CO2 entsteht", "CO2 forms", "CO3 forms"),
        ("E = mc²", "E = mc²", "E = mc³"),
    ] {
        assert_eq!(check(&says(own), right, "en"), Ok(()), "{right}");
        assert!(check(&says(own), wrong, "en").is_err(), "{wrong}");
    }
    let mut steps = says("");
    steps.value = Value::Steps(vec!["5 kg zugeben".into(), "20 s warten".into()]);
    assert_eq!(check(&steps, "Add 5 kg, then wait 20 s.", "en"), Ok(()));
    assert!(check(&steps, "Add 5 kg, then wait 20 m.", "en").is_err());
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
