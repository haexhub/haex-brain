use crate::claim::{ClaimType, StructuredValue, Value};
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
