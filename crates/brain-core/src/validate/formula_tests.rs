use crate::claim::{ClaimType, StructuredValue, Value};
use crate::validate::test_helpers_tests::*;
use crate::validate::{Part, Validated, ValidationFailure};

const DE: &str = "Für kleine Auslenkungen gilt T = 2π √(l/g).";
const EN: &str = "For small deflections T = 2π √(l/g) holds.";

fn formula(expression: &str) -> StructuredValue {
    StructuredValue::new(surface("T"), None, Value::Expression(expression.into()))
}

fn run(
    claim: &StructuredValue,
    quote: &str,
    lang: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::Formula, claim, quote, lang)
}

#[test]
fn a_formula_matches_after_normalising_the_expression() {
    for expression in [
        "T = 2π √(l/g)",
        "T=2π√(l/g)",
        "T = 2 * π * √(l / g)",
        "T = 2·π·√(l/g)",
    ] {
        run(&formula(expression), DE, "de").unwrap_or_else(|f| panic!("{expression}: {f:?}"));
        run(&formula(expression), EN, "en").unwrap_or_else(|f| panic!("{expression}: {f:?}"));
    }
}

#[test]
fn a_different_formula_is_not_supported() {
    for expression in [
        "T = 2π √(g/l)",
        "T = π √(l/g)",
        "T = 2π (l/g)",
        "T = 2π √(l/g) + 1",
    ] {
        let found = run(&formula(expression), DE, "de").unwrap_err();
        assert!(
            matches!(
                &found[..],
                [ValidationFailure::Unsupported {
                    part: Part::Value,
                    ..
                }]
            ),
            "{expression}: {found:?}"
        );
    }
}

#[test]
fn a_formula_is_not_found_inside_a_longer_symbol_or_number() {
    let quote = "Es gilt T = 2π √(l/g) und E = 12 m.";
    assert!(run(&formula("E = 1 m"), quote, "de").is_err());
    assert!(run(&formula("E = 2 m"), quote, "de").is_err());
    run(&formula("E = 12 m"), quote, "de").unwrap();
}

#[test]
fn superscripts_and_carets_are_the_same_power() {
    let quote = "Die Energie beträgt E = m c² im Ruhesystem.";
    let a = StructuredValue::new(
        surface("Energie"),
        None,
        Value::Expression("E = m c^2".into()),
    );
    run(&a, quote, "de").unwrap();
    let b = StructuredValue::new(
        surface("Energie"),
        None,
        Value::Expression("E = m c³".into()),
    );
    assert!(run(&b, quote, "de").is_err());
}

#[test]
fn the_scope_of_a_formula_must_be_in_the_quote() {
    let mut claim = formula("T = 2π √(l/g)");
    claim.scope.push(surface("kleine Auslenkungen"));
    run(&claim, DE, "de").unwrap();
    claim.scope = vec![surface("große Auslenkungen")];
    let found = run(&claim, DE, "de").unwrap_err();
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
fn a_formula_the_quote_denies_cannot_be_stored_as_true() {
    let quote = "Es gilt nicht E = m c².";
    let claim = StructuredValue::new(surface("E"), None, Value::Expression("E = m c²".into()));
    let found = run(&claim, quote, "de").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { .. }]),
        "{found:?}"
    );
}

#[test]
fn the_subject_of_a_formula_must_be_in_the_quote() {
    let claim = StructuredValue::new(
        surface("Schwingungsdauer"),
        None,
        Value::Expression("T = 2π √(l/g)".into()),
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
}
