use crate::claim::{ClaimType, StructuredValue, Value};
use crate::lang::HedgeKind;
use crate::validate::test_helpers_tests::*;
use crate::validate::{Part, Validated, ValidationFailure};

fn run(
    claim: &StructuredValue,
    quote: &str,
    lang: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::Definition, claim, quote, lang)
}

const DE: &str = "Eine Primzahl ist eine natürliche Zahl mit genau zwei Teilern.";
const EN: &str = "A prime number is a natural number with exactly two divisors.";

#[test]
fn the_term_and_its_definition_are_found_in_one_sentence() {
    let de = text_claim(
        term("prime_number"),
        None,
        "natürliche Zahl mit genau zwei Teilern",
    );
    run(&de, DE, "de").unwrap();
    let en = text_claim(
        term("prime_number"),
        None,
        "natural number with exactly two divisors",
    );
    run(&en, EN, "en").unwrap();
}

#[test]
fn the_same_term_id_is_supported_by_each_languages_surface_form() {
    let claim = text_claim(term("prime_number"), None, "natural number");
    assert!(
        run(&claim, DE, "de").is_err(),
        "an English phrase is not in the German quote"
    );
    let claim = text_claim(term("prime_number"), None, "natürliche Zahl");
    assert!(run(&claim, EN, "en").is_err());
}

#[test]
fn the_defining_text_must_occur_in_the_quote() {
    let claim = text_claim(
        term("prime_number"),
        None,
        "natürliche Zahl mit genau drei Teilern",
    );
    let found = run(&claim, DE, "de").unwrap_err();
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
fn the_term_must_occur_in_the_quote() {
    let claim = text_claim(
        term("matrix"),
        None,
        "natürliche Zahl mit genau zwei Teilern",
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

#[test]
fn the_definition_must_belong_to_the_term_not_to_another_sentence() {
    let quote = "Eine Primzahl ist selten. Eine Matrix ist ein Zahlenschema.";
    let wrong = text_claim(term("prime_number"), None, "ein Zahlenschema");
    let found = run(&wrong, quote, "de").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::NotBound { .. }]),
        "{found:?}"
    );
    let right = text_claim(term("matrix"), None, "ein Zahlenschema");
    run(&right, quote, "de").unwrap();
}

#[test]
fn a_definition_may_be_given_as_a_mathematical_expression() {
    let quote = "Die Ableitung ist definiert als f'(x) = lim (f(x+h) - f(x)) / h.";
    let claim = StructuredValue::new(
        term("derivative"),
        None,
        Value::Expression("f'(x) = lim (f(x + h) − f(x)) / h".into()),
    );
    run(&claim, quote, "de").unwrap();
    let wrong = StructuredValue::new(
        term("derivative"),
        None,
        Value::Expression("f'(x) = lim (f(x + h) + f(x)) / h".into()),
    );
    assert!(run(&wrong, quote, "de").is_err());
}

#[test]
fn a_definition_may_name_a_controlled_term() {
    let quote = "Die kinetische Energie ist eine Form der Energie.";
    let claim = StructuredValue::new(term("kinetic_energy"), None, Value::Term("energy".into()));
    run(&claim, quote, "de").unwrap();
    let claim = StructuredValue::new(term("kinetic_energy"), None, Value::Term("momentum".into()));
    assert!(run(&claim, quote, "de").is_err());
}

fn defined(subject: &str, property: Option<&str>, value: &str) -> StructuredValue {
    text_claim(surface(subject), property.map(surface), value)
}

#[test]
fn a_property_of_the_claim_must_bind_to_the_subject_and_value() {
    let quote = "Alpha is a number. Beta has mass.";
    assert!(run(&defined("Alpha", Some("mass"), "a number"), quote, "en").is_err());
    run(&defined("Alpha", None, "a number"), quote, "en").unwrap();
    let quote = "Alpha ist eine Zahl. Beta hat Masse.";
    assert!(run(&defined("Alpha", Some("Masse"), "eine Zahl"), quote, "de").is_err());
    run(&defined("Alpha", None, "eine Zahl"), quote, "de").unwrap();
    run(
        &defined("Alpha", Some("mass"), "a number"),
        "Alpha is a number with mass.",
        "en",
    )
    .unwrap();
}

#[test]
fn a_definition_belongs_to_its_own_subject_within_a_sentence() {
    let quote = "Alpha is a scalar, and Beta is a vector.";
    assert!(run(&defined("Alpha", None, "a vector"), quote, "en").is_err());
    run(&defined("Beta", None, "a vector"), quote, "en").unwrap();
    run(&defined("Alpha", None, "a scalar"), quote, "en").unwrap();
    let quote = "Alpha ist ein Skalar, und Beta ist ein Vektor.";
    assert!(run(&defined("Alpha", None, "ein Vektor"), quote, "de").is_err());
    run(&defined("Beta", None, "ein Vektor"), quote, "de").unwrap();
    run(
        &defined("Alpha", None, "scalar"),
        "In physics, Alpha is a scalar.",
        "en",
    )
    .unwrap();
}

#[test]
fn a_parenthetical_comma_clause_keeps_its_sentence_subject() {
    run(
        &defined("Alpha", None, "a scalar"),
        "Alpha, by definition, is a scalar.",
        "en",
    )
    .unwrap();
    assert!(run(
        &defined("Alpha", None, "a vector"),
        "Alpha is a scalar, and Beta is a vector.",
        "en"
    )
    .is_err());
}

#[test]
fn a_supported_repetition_wins_over_the_first_unsupported_one() {
    let quote = "For integers Alpha is a number. For reals Alpha is a number.";
    let mut claim = defined("Alpha", None, "a number");
    claim.scope.push(surface("reals"));
    run(&claim, quote, "en").unwrap();
    let quote = "Für ganze Zahlen ist Alpha eine Zahl. Für reelle Zahlen ist Alpha eine Zahl.";
    let mut claim = defined("Alpha", None, "eine Zahl");
    claim.scope.push(surface("reelle Zahlen"));
    run(&claim, quote, "de").unwrap();
    claim.scope = vec![surface("komplexe Zahlen")];
    assert!(run(&claim, quote, "de").is_err());
}

#[test]
fn a_definition_expression_must_be_complete() {
    let claim = |expression: &str| {
        StructuredValue::new(surface("x"), None, Value::Expression(expression.to_owned()))
    };
    assert!(run(&claim("x = 1"), "x = 1 + 2.", "en").is_err());
    assert!(run(&claim("x = 2"), "x = 2 * 3.", "en").is_err());
    run(&claim("x = 1 + 2"), "x = 1 + 2.", "en").unwrap();
    run(&claim("x = 1"), "Here x = 1 holds.", "en").unwrap();
}

#[test]
fn a_numeric_hedge_in_a_text_valued_claim_must_be_carried_by_the_claim() {
    let quote = "The engine lasts about 10 years.";
    let mut claim = defined("engine", None, "10 years");
    let found = run(&claim, quote, "en").unwrap_err();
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
    claim.qualification.insert(HedgeKind::Approximation);
    run(&claim, quote, "en").unwrap();
    let de = "Der Motor hält etwa 10 Jahre.";
    let mut claim = defined("Motor", None, "10 Jahre");
    assert!(run(&claim, de, "de").is_err());
    claim.qualification.insert(HedgeKind::Approximation);
    run(&claim, de, "de").unwrap();
    let exact = defined("engine", None, "10 years");
    run(&exact, "The engine lasts 10 years.", "en").unwrap();
}

#[test]
fn a_phrase_does_not_match_across_a_sentence_boundary() {
    let claim = defined("method", None, "is safe");
    assert!(run(&claim, "The method is. Safe alternatives exist.", "en").is_err());
    run(&claim, "The method is safe.", "en").unwrap();
    run(&claim, "The METHOD is SAFE.", "en").unwrap();
    let claim = defined("Methode", None, "ist sicher");
    assert!(run(
        &claim,
        "Die Methode ist. Sichere Alternativen gibt es.",
        "de"
    )
    .is_err());
    run(&claim, "Die Methode ist sicher.", "de").unwrap();
}
