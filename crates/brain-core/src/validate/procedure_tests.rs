use crate::claim::{ClaimType, StructuredValue, Value};
use crate::validate::test_helpers_tests::*;
use crate::validate::{Part, Validated, ValidationFailure};

const QUOTE: &str = "First install the package, then run the tests, finally publish the release.";

fn steps(list: &[&str]) -> StructuredValue {
    StructuredValue::new(
        surface("release"),
        None,
        Value::Steps(list.iter().map(|s| (*s).to_owned()).collect()),
    )
}

fn run(claim: &StructuredValue, quote: &str) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::Procedure, claim, quote, "en")
}

#[test]
fn the_steps_in_the_order_of_the_quote_are_accepted() {
    run(
        &steps(&[
            "install the package",
            "run the tests",
            "publish the release",
        ]),
        QUOTE,
    )
    .unwrap();
    run(
        &steps(&["install the package", "publish the release"]),
        QUOTE,
    )
    .unwrap();
}

#[test]
fn steps_in_another_order_are_refused() {
    let found = run(&steps(&["run the tests", "install the package"]), QUOTE).unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::StepsOutOfOrder(step)] if step == "install the package"),
        "{found:?}"
    );
}

#[test]
fn a_step_the_quote_does_not_contain_is_refused() {
    let found = run(
        &steps(&["install the package", "deploy to production"]),
        QUOTE,
    )
    .unwrap_err();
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
fn a_procedure_without_steps_is_refused() {
    let found = run(&steps(&[]), QUOTE).unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::WrongShape { .. }]),
        "{found:?}"
    );
}

#[test]
fn a_forbidden_step_cannot_become_a_required_one() {
    let quote =
        "First install the package, then do not run the tests, finally publish the release.";
    let found = run(&steps(&["install the package", "run the tests"]), quote).unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { .. }]),
        "{found:?}"
    );
}

#[test]
fn the_subject_of_the_procedure_must_be_in_the_quote() {
    let mut claim = steps(&["install the package"]);
    claim.subject = surface("migration");
    let found = run(&claim, QUOTE).unwrap_err();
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
}
