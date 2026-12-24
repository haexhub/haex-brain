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
fn an_incomplete_superscript_expression_returns_a_validation_error() {
    let incomplete = StructuredValue::new(surface("x"), None, Value::Expression("x = 2^".into()));
    assert!(run(&incomplete, "x = 2².", "en").is_err());
    let complete = StructuredValue::new(surface("x"), None, Value::Expression("x = 2^2".into()));
    run(&complete, "x = 2².", "en").unwrap();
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

fn formula_of(subject: &str, property: Option<&str>, expression: &str) -> StructuredValue {
    StructuredValue::new(
        surface(subject),
        property.map(surface),
        Value::Expression(expression.into()),
    )
}

#[test]
fn a_match_that_truncates_the_quoted_expression_is_rejected() {
    let sum = formula_of("x", None, "x = 1");
    assert!(run(&sum, "x = 1 + 2.", "en").is_err());
    assert!(run(&sum, "x = 1 + 2 gilt.", "de").is_err());
    run(&formula_of("x", None, "x = 1 + 2"), "x = 1 + 2.", "en").unwrap();
    let factor = formula_of("T", None, "T = 2");
    assert!(run(&factor, DE, "de").is_err(), "2π is not 2");
    assert!(run(&factor, EN, "en").is_err());
    assert!(run(&formula_of("x", None, "x = 2"), "x = 2 * 3.", "en").is_err());
    assert!(run(&formula_of("x", None, "x = 2"), "x = 2 \u{b7} 3.", "en").is_err());
    let power = formula_of("E", None, "E = m c");
    assert!(run(&power, "Es gilt E = m c².", "de").is_err());
    assert!(run(&power, "It holds that E = m c^2.", "en").is_err());
    assert!(run(&formula_of("x", None, "x = 1"), "y + x = 1.", "en").is_err());
}

#[test]
fn a_complete_expression_inside_prose_is_still_supported() {
    run(&formula_of("x", None, "x = 1"), "Here x = 1 holds.", "en").unwrap();
    run(
        &formula_of("x", None, "x = 1"),
        "Hier gilt x = 1, dann weiter.",
        "de",
    )
    .unwrap();
    run(
        &formula_of("x", None, "x = 1"),
        "We see (x = 1) here.",
        "en",
    )
    .unwrap();
    run(
        &formula_of("x", None, "x = 1"),
        "It holds that x = 1.",
        "en",
    )
    .unwrap();
}

#[test]
fn a_subject_of_a_formula_is_bound_to_its_own_expression() {
    let quote = "Alpha uses x = 1, and Beta uses y = 2.";
    assert!(run(&formula_of("Alpha", None, "y = 2"), quote, "en").is_err());
    run(&formula_of("Beta", None, "y = 2"), quote, "en").unwrap();
    run(&formula_of("Alpha", None, "x = 1"), quote, "en").unwrap();
    let quote = "Alpha verwendet x = 1, und Beta verwendet y = 2.";
    assert!(run(&formula_of("Alpha", None, "y = 2"), quote, "de").is_err());
    run(&formula_of("Beta", None, "y = 2"), quote, "de").unwrap();
}

#[test]
fn a_property_of_a_formula_claim_must_bind_to_the_subject_and_expression() {
    let quote = "Alpha uses x = 1. Beta has mass.";
    assert!(run(&formula_of("Alpha", Some("mass"), "x = 1"), quote, "en").is_err());
    run(&formula_of("Alpha", None, "x = 1"), quote, "en").unwrap();
    let quote = "Alpha verwendet x = 1. Beta hat Masse.";
    assert!(run(&formula_of("Alpha", Some("Masse"), "x = 1"), quote, "de").is_err());
    run(
        &formula_of("Alpha", Some("mass"), "x = 1"),
        "Alpha has mass and uses x = 1.",
        "en",
    )
    .unwrap();
}

#[test]
fn a_supported_repetition_of_a_formula_wins_over_the_first_one() {
    let quote = "For integers Alpha uses x = 1. For reals Alpha uses x = 1.";
    let mut claim = formula_of("Alpha", None, "x = 1");
    claim.scope.push(surface("reals"));
    run(&claim, quote, "en").unwrap();
    let quote = "Für ganze Zahlen verwendet Alpha x = 1. Für reelle Zahlen verwendet Alpha x = 1.";
    let mut claim = formula_of("Alpha", None, "x = 1");
    claim.scope.push(surface("reelle Zahlen"));
    run(&claim, quote, "de").unwrap();
    claim.scope = vec![surface("komplexe Zahlen")];
    assert!(run(&claim, quote, "de").is_err());
}

#[test]
fn a_relation_left_out_of_the_quoted_expression_is_a_truncation() {
    for quote in [
        "Here 0 < T = 2π holds.",
        "Here T = 2π ≈ 6 holds.",
        "Here T = 2π ± 1 holds.",
    ] {
        assert!(run(&formula("T = 2π"), quote, "en").is_err(), "{quote}");
    }
    run(&formula("0 < T = 2π"), "Here 0 < T = 2π holds.", "en").unwrap();
}
