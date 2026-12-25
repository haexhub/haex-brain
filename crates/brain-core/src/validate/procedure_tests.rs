use crate::claim::{ClaimType, StructuredValue, Value};
use crate::lang::{BoundRelation, HedgeKind};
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

fn procedure(subject: &str, list: &[&str]) -> StructuredValue {
    StructuredValue::new(
        surface(subject),
        None,
        Value::Steps(list.iter().map(|s| (*s).to_owned()).collect()),
    )
}

fn run_in(
    claim: &StructuredValue,
    quote: &str,
    lang: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::Procedure, claim, quote, lang)
}

#[test]
fn the_sign_of_a_number_in_a_step_is_part_of_the_step() {
    let quote = "For the release, set the temperature to -5 \u{b0}C.";
    assert!(run(
        &procedure("release", &["set the temperature to 5 \u{b0}C"]),
        quote
    )
    .is_err());
    run(
        &procedure("release", &["set the temperature to -5 \u{b0}C"]),
        quote,
    )
    .unwrap();
    let de = "Für das Release stelle die Temperatur auf -5 \u{b0}C ein.";
    assert!(run_in(
        &procedure("Release", &["stelle die Temperatur auf 5 \u{b0}C ein"]),
        de,
        "de"
    )
    .is_err());
    run_in(
        &procedure("Release", &["stelle die Temperatur auf -5 \u{b0}C ein"]),
        de,
        "de",
    )
    .unwrap();
}

#[test]
fn an_approximation_after_the_number_of_a_step_must_be_carried_by_the_claim() {
    let quote = "For the release, wait 10 seconds approximately.";
    let found = run(&procedure("release", &["wait 10 seconds"]), quote).unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::HedgeDropped {
                kind: HedgeKind::Approximation,
                ..
            }]
        ),
        "{found:?}"
    );
    let mut claim = procedure("release", &["wait 10 seconds"]);
    claim.qualification.insert(HedgeKind::Approximation);
    run(&claim, quote).unwrap();
    let mut claim = procedure("release", &["wait 10 seconds"]);
    claim.qualification.insert(HedgeKind::Bound);
    claim.bound_qualifiers.insert(BoundRelation::AtLeast);
    assert!(run(&claim, quote).is_err(), "no bound in the quote");
}

#[test]
fn a_cue_written_in_the_step_is_carried_by_the_step() {
    run(
        &procedure("release", &["wait at least 10 seconds"]),
        "For the release, wait at least 10 seconds.",
    )
    .unwrap();
}

#[test]
fn a_trailing_bound_after_the_number_of_a_step_is_not_dropped() {
    let quote = "For the release, wait 10 seconds at least.";
    assert!(run(&procedure("release", &["wait 10 seconds"]), quote).is_err());
    let mut claim = procedure("release", &["wait 10 seconds"]);
    claim.qualification.insert(HedgeKind::Bound);
    claim.bound_qualifiers.insert(BoundRelation::AtLeast);
    run(&claim, quote).unwrap();
    let de = "Für das Release warte 10 Sekunden mindestens.";
    let found = run_in(&procedure("Release", &["warte 10 Sekunden"]), de, "de").unwrap_err();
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
    let mut claim = procedure("Release", &["warte 10 Sekunden"]);
    claim.qualification.insert(HedgeKind::Bound);
    claim.bound_qualifiers.insert(BoundRelation::AtLeast);
    run_in(&claim, de, "de").unwrap();
}

#[test]
fn the_steps_belong_to_the_claimed_procedure() {
    let quote = "The migration is unrelated. For the release, install the package.";
    assert!(run(&procedure("migration", &["install the package"]), quote).is_err());
    run(&procedure("release", &["install the package"]), quote).unwrap();
    let de = "Die Migration ist unabhängig. Für das Release installiere das Paket.";
    assert!(run_in(
        &procedure("Migration", &["installiere das Paket"]),
        de,
        "de"
    )
    .is_err());
    run_in(&procedure("Release", &["installiere das Paket"]), de, "de").unwrap();
}

#[test]
fn a_subject_may_introduce_several_step_clauses() {
    let quote = "For the release, install the package, then run the tests. Finally publish it.";
    run(
        &procedure(
            "release",
            &["install the package", "run the tests", "publish it"],
        ),
        quote,
    )
    .unwrap();
}

#[test]
fn a_step_may_end_with_a_bare_number() {
    let quote = "For the release add 5 and stir, then add 2 kg and wait.";
    run(&steps(&["add 5", "stir"]), quote).unwrap();
    assert!(
        run(&steps(&["add 2"]), quote).is_err(),
        "the unit is cut off"
    );
    let quote = "For the release add about 5 and stir.";
    let found = run(&steps(&["5"]), quote).unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::HedgeDropped { .. }]),
        "{found:?}"
    );
}

#[test]
fn a_sign_before_the_number_of_a_step_is_part_of_the_step() {
    let quote = "For the release wait >5 and stir.";
    assert!(
        run(&steps(&["wait 5"]), quote).is_err(),
        "the bound is lost"
    );
    run(&steps(&["wait >5"]), quote).unwrap();
    assert!(run(&steps(&["wait <5"]), quote).is_err());
    let plain = "For the release wait 5 and stir.";
    assert!(run(&steps(&["wait >5"]), plain).is_err(), "no such bound");
}

#[test]
fn a_step_keeps_the_uncertainty_of_its_quantity() {
    let quote = "For the release, weigh 1.50 kg ± 0.02 kg.";
    run(&steps(&["weigh 1.50 kg ± 0.02 kg"]), quote).unwrap();
    assert!(run(&steps(&["weigh 1.50 kg"]), quote).is_err());
}
