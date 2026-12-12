use crate::claim::{ClaimKind, ClaimType, PartialDate, Position, StructuredValue};
use crate::lang::{BoundRelation, HedgeKind};
use crate::validate::test_helpers_tests::*;
use crate::validate::{Part, Validated, ValidationFailure, ValidationFlag};

const QUOTE: &str = "Experts consider the method probably secure.";

fn assessment() -> StructuredValue {
    let mut claim = text_claim(surface("method"), None, "probably secure");
    claim.qualification.insert(HedgeKind::Epistemic);
    claim.position = Some(Position {
        holder: "Example Institute".into(),
        given_on: Some(PartialDate {
            year: 2026,
            month: Some(3),
            day: None,
        }),
    });
    claim
}

fn run(
    ty: ClaimType,
    claim: &StructuredValue,
    quote: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ty, claim, quote, "en")
}

#[test]
fn an_assessment_with_holder_and_date_is_a_position_never_a_fact() {
    let result = run(ClaimType::Assessment, &assessment(), QUOTE).unwrap();
    assert_eq!(result.kind, ClaimKind::Position);
}

#[test]
fn an_assessment_needs_its_holder_and_the_date_it_was_given() {
    let mut claim = assessment();
    claim.position = None;
    let found = run(ClaimType::Assessment, &claim, QUOTE).unwrap_err();
    assert_eq!(found, vec![ValidationFailure::Missing(Part::Holder)]);

    let mut claim = assessment();
    claim.position.as_mut().unwrap().given_on = None;
    let found = run(ClaimType::Assessment, &claim, QUOTE).unwrap_err();
    assert_eq!(found, vec![ValidationFailure::Missing(Part::Date)]);

    let mut claim = assessment();
    claim.position.as_mut().unwrap().holder = "  ".into();
    let found = run(ClaimType::Assessment, &claim, QUOTE).unwrap_err();
    assert_eq!(found, vec![ValidationFailure::Missing(Part::Holder)]);
}

#[test]
fn an_opinion_needs_a_holder_but_not_a_date() {
    let mut claim = assessment();
    claim.position.as_mut().unwrap().given_on = None;
    let result = run(ClaimType::Opinion, &claim, QUOTE).unwrap();
    assert_eq!(result.kind, ClaimKind::Position);
    claim.position = None;
    let found = run(ClaimType::Opinion, &claim, QUOTE).unwrap_err();
    assert_eq!(found, vec![ValidationFailure::Missing(Part::Holder)]);
}

#[test]
fn the_stated_position_must_be_in_the_quote_with_its_hedge() {
    let mut claim = assessment();
    claim.value = crate::claim::Value::Text("secure".into());
    claim.qualification.clear();
    let found = run(ClaimType::Assessment, &claim, QUOTE).unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::HedgeDropped { .. }]),
        "{found:?}"
    );

    let mut claim = assessment();
    claim.value = crate::claim::Value::Text("completely broken".into());
    let found = run(ClaimType::Assessment, &claim, QUOTE).unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Value,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn a_holder_the_quote_does_not_name_is_flagged_not_refused() {
    let result = run(ClaimType::Assessment, &assessment(), QUOTE).unwrap();
    assert!(result.flags.contains(&ValidationFlag::HolderNotInQuote));
    let named = "Example Institute considers the method probably secure.";
    let result = run(ClaimType::Assessment, &assessment(), named).unwrap();
    assert!(!result.flags.contains(&ValidationFlag::HolderNotInQuote));
}

#[test]
fn two_opinions_on_one_question_are_both_accepted() {
    let mut first = assessment();
    first.position.as_mut().unwrap().holder = "School A".into();
    let mut second = assessment();
    second.position.as_mut().unwrap().holder = "School B".into();
    let a = run(ClaimType::Opinion, &first, QUOTE).unwrap();
    let b = run(ClaimType::Opinion, &second, QUOTE).unwrap();
    assert_eq!((a.kind, b.kind), (ClaimKind::Position, ClaimKind::Position));
}

fn opinion(subject: &str, property: Option<&str>, statement: &str) -> StructuredValue {
    let mut claim = text_claim(surface(subject), property.map(surface), statement);
    claim.position = Some(Position {
        holder: "Institute".into(),
        given_on: None,
    });
    claim
}

fn run_de(
    ty: ClaimType,
    claim: &StructuredValue,
    quote: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ty, claim, quote, "de")
}

#[test]
fn a_property_of_a_position_must_bind_to_the_subject_and_statement() {
    let quote = "Institute considers the method secure. The speed is unknown.";
    let claim = opinion("method", Some("speed"), "secure");
    assert!(run(ClaimType::Opinion, &claim, quote).is_err());
    run(
        ClaimType::Opinion,
        &opinion("method", None, "secure"),
        quote,
    )
    .unwrap();
    let quote = "Das Institut hält die Methode für sicher. Die Geschwindigkeit ist unbekannt.";
    let claim = opinion("Methode", Some("Geschwindigkeit"), "sicher");
    assert!(run_de(ClaimType::Opinion, &claim, quote).is_err());
    run_de(
        ClaimType::Opinion,
        &opinion("Methode", None, "sicher"),
        quote,
    )
    .unwrap();
    run(
        ClaimType::Opinion,
        &opinion("method", Some("speed"), "secure"),
        "Institute considers the method speed secure.",
    )
    .unwrap();
}

#[test]
fn a_bound_in_the_statement_of_a_position_must_be_carried_by_the_claim() {
    let quote = "Institute considers the method at least 10 years old.";
    let mut claim = opinion("method", None, "10 years old");
    let found = run(ClaimType::Opinion, &claim, quote).unwrap_err();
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
    claim.qualification.insert(HedgeKind::Bound);
    claim.bound_qualifiers.insert(BoundRelation::AtLeast);
    run(ClaimType::Opinion, &claim, quote).unwrap();
    let de = "Das Institut hält die Methode für mindestens 10 Jahre alt.";
    let mut claim = opinion("Methode", None, "10 Jahre alt");
    assert!(run_de(ClaimType::Opinion, &claim, de).is_err());
    claim.qualification.insert(HedgeKind::Bound);
    claim.bound_qualifiers.insert(BoundRelation::AtLeast);
    run_de(ClaimType::Opinion, &claim, de).unwrap();
}

#[test]
fn a_condition_of_a_position_binds_to_the_position_not_to_another_clause() {
    let mut claim = opinion("method", None, "works");
    claim.scope.push(surface("in vacuum"));
    let quote = "The method works, the control is in vacuum.";
    assert!(run(ClaimType::Opinion, &claim, quote).is_err());
    run(ClaimType::Opinion, &claim, "The method works in vacuum.").unwrap();
    let mut claim = opinion("Methode", None, "funktioniert");
    claim.scope.push(surface("im Vakuum"));
    let quote = "Die Methode funktioniert, die Kontrolle ist im Vakuum.";
    assert!(run_de(ClaimType::Opinion, &claim, quote).is_err());
    run_de(
        ClaimType::Opinion,
        &claim,
        "Die Methode funktioniert im Vakuum.",
    )
    .unwrap();
}
