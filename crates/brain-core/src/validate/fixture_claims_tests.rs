//! Claims checked against the real fixture sources through the whole chain: verify the quote in
//! the archived text, then validate the claim against the text the source actually has.

use std::fs;
use std::path::PathBuf;

use crate::claim::{ClaimType, Polarity, StructuredValue};
use crate::error::QuoteError;
use crate::lang::HedgeKind;
use crate::ports::Timestamp;
use crate::quote::{verify_quote, ExtractedText, QuoteSubmission, VerificationContext};
use crate::validate::test_helpers_tests::*;
use crate::validate::ValidationFailure;

fn source(path: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::read_to_string(root.join(path)).unwrap()
}

/// The text of the quote as the archived source has it, after the verifier found it.
fn archived_quote(path: &str, language: &str, quote: &str) -> String {
    let text = source(path);
    let context = VerificationContext::new(Timestamp::from_unix_seconds(0), "fixture");
    verify_quote(
        &ExtractedText::new(&text),
        language,
        &QuoteSubmission {
            text: quote,
            language,
        },
        &context,
    )
    .map_err(|e: QuoteError| e.to_string())
    .unwrap()
    .exact_text()
    .to_owned()
}

#[test]
fn a_negation_in_both_publications_must_be_kept() {
    let de = archived_quote(
        "de/university_publication.txt",
        "de",
        "Bewegungsgleichung ist nicht in geschlossener Form lösbar, sobald der",
    );
    let mut claim = text_claim(
        surface("Bewegungsgleichung"),
        None,
        "in geschlossener Form lösbar",
    );
    let found = failures(ClaimType::Definition, &claim, &de, "de");
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { cue }] if cue == "nicht"),
        "{found:?}"
    );
    claim.polarity = Polarity::Negated;
    accepted(ClaimType::Definition, &claim, &de, "de");

    let en = archived_quote(
        "en/university_publication.txt",
        "en",
        "motion has no closed-form solution once the deflection angle becomes",
    );
    let mut claim = text_claim(surface("motion"), None, "closed-form solution");
    assert!(run(ClaimType::Definition, &claim, &en, "en").is_err());
    claim.polarity = Polarity::Negated;
    accepted(ClaimType::Definition, &claim, &en, "en");
}

#[test]
fn a_hyphenated_and_a_ligature_quote_validate_against_the_joined_words() {
    let hyphenated = archived_quote(
        "de/university_publication.txt",
        "de",
        "Die Geschwindigkeit der Pendelmasse wird dabei aus den letzten beiden Orten bestimmt",
    );
    assert!(
        hyphenated.contains("Ge-\n"),
        "the archived text keeps its line break"
    );
    let claim = text_claim(
        surface("Geschwindigkeit der Pendelmasse"),
        None,
        "aus den letzten beiden Orten bestimmt",
    );
    accepted(ClaimType::Definition, &claim, &hyphenated, "de");

    let ligature = archived_quote(
        "de/university_publication.txt",
        "de",
        "Wir finden keinen Hinweis darauf, dass die Wahl der",
    );
    let mut claim = text_claim(surface("Hinweis"), None, "finden");
    assert!(run(ClaimType::Definition, &claim, &ligature, "de").is_err());
    claim.polarity = Polarity::Negated;
    accepted(ClaimType::Definition, &claim, &ligature, "de");
}

#[test]
fn measured_values_of_the_fixtures_bind_in_both_notations() {
    let de = archived_quote(
        "de/university_publication.txt",
        "de",
        "Die Schrittweite beträgt 0,01 s, die Simulation umfasst 1.000 Schritte.",
    );
    accepted(
        ClaimType::MeasuredValue,
        &measured(surface("Schrittweite"), None, measure(0.01, "s")),
        &de,
        "de",
    );
    let en = archived_quote(
        "en/university_publication.txt",
        "en",
        "The step size is 0.01 s and the simulation covers 1,000 steps.",
    );
    accepted(
        ClaimType::MeasuredValue,
        &measured(surface("step size"), None, measure(0.01, "s")),
        &en,
        "en",
    );
    let wrong = measured(surface("step size"), None, measure(1000.0, "s"));
    assert!(run(ClaimType::MeasuredValue, &wrong, &en, "en").is_err());
}

#[test]
fn a_reported_statement_of_the_tabloid_cannot_become_a_plain_fact() {
    let de = archived_quote(
        "de/tabloid_article.txt",
        "de",
        "Hobby-Erfinder behauptet, eine Maschine gebaut zu haben, die angeblich",
    );
    let mut claim = text_claim(
        surface("Hobby-Erfinder"),
        None,
        "eine Maschine gebaut zu haben",
    );
    let found = failures(ClaimType::Definition, &claim, &de, "de");
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::HedgeDropped {
                kind: HedgeKind::Reported,
                ..
            }]
        ),
        "{found:?}"
    );
    claim.qualification.insert(HedgeKind::Reported);
    accepted(ClaimType::Definition, &claim, &de, "de");

    let en = archived_quote(
        "en/tabloid_article.txt",
        "en",
        "It allegedly happened in a garage on the edge of town: a",
    );
    let claim = text_claim(surface("garage"), None, "happened");
    let found = failures(ClaimType::Definition, &claim, &en, "en");
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::HedgeDropped {
                kind: HedgeKind::Reported,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn a_denial_of_the_tabloid_is_a_negation_the_claim_must_carry() {
    let de = archived_quote(
        "de/tabloid_article.txt",
        "de",
        "Ein Beweis liegt bislang nicht vor, und unabhängige Messungen gibt es keine.",
    );
    let mut claim = text_claim(surface("Beweis"), None, "liegt bislang");
    assert!(run(ClaimType::Definition, &claim, &de, "de").is_err());
    claim.polarity = Polarity::Negated;
    accepted(ClaimType::Definition, &claim, &de, "de");

    let en = archived_quote(
        "en/tabloid_article.txt",
        "en",
        "There is no proof so far, and no independent measurements exist.",
    );
    let affirmed = text_claim(surface("independent measurements"), None, "exist");
    assert!(run(ClaimType::Definition, &affirmed, &en, "en").is_err());
}

#[test]
fn a_formula_and_a_period_of_the_fixtures() {
    let en = archived_quote(
        "en/reference_work.html",
        "en",
        "For small deflections T = 2π √(l/g) holds.",
    );
    let claim = StructuredValue::new(
        surface("T"),
        None,
        crate::claim::Value::Expression("T = 2π √(l/g)".into()),
    );
    accepted(ClaimType::Formula, &claim, &en, "en");

    let text = archived_quote(
        "de/plain_text.txt",
        "de",
        "Mittelwert: 40,37 s, daraus folgt eine Schwingungsdauer von 2,02 s.",
    );
    accepted(
        ClaimType::MeasuredValue,
        &measured(surface("Schwingungsdauer"), None, measure(2.02, "s")),
        &text,
        "de",
    );
    assert!(run(
        ClaimType::MeasuredValue,
        &measured(surface("Schwingungsdauer"), None, measure(40.37, "s")),
        &text,
        "de"
    )
    .is_err());
}
