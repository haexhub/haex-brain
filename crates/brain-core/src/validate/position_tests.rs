use crate::claim::{ClaimKind, ClaimType, PartialDate, Position, StructuredValue};
use crate::lang::HedgeKind;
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
