use std::fs;
use std::path::PathBuf;

use serde::Deserialize;

use super::*;
use crate::error::QuoteError;
use crate::ports::Timestamp;

const SOURCE: &str = "Die Ener-\ngieerhaltung ist damit eine Eigenschaft des Verfahrens.\n\
Wir \u{fb01}nden keinen Hinweis; g = 9,81\u{a0}m/s\u{b2}. Euler-\nVerfahren, closed-\nform.";

fn context() -> VerificationContext<'static> {
    VerificationContext::new(Timestamp::from_unix_seconds(1_700_000_000), "device-a")
}

fn verify(quote: &str, language: &str) -> Result<VerifiedQuote, QuoteError> {
    verify_quote(
        SOURCE,
        "de",
        &QuoteSubmission {
            text: quote,
            language,
        },
        &context(),
    )
}

#[test]
fn an_exact_quote_is_found_and_located_in_the_archived_text() {
    let found = verify("Eigenschaft des Verfahrens", "de").unwrap();
    assert_eq!(found.exact_text(), "Eigenschaft des Verfahrens");
    assert_eq!(&SOURCE[found.archived_span()], "Eigenschaft des Verfahrens");
}

#[test]
fn one_word_changed_is_not_found() {
    assert_eq!(
        verify("Eigenschaft des Pendels", "de").unwrap_err(),
        QuoteError::NotFound
    );
}

#[test]
fn case_matters() {
    assert_eq!(
        verify("eigenschaft des verfahrens", "de").unwrap_err(),
        QuoteError::NotFound
    );
}

#[test]
fn whitespace_hyphenation_ligature_and_unicode_differences_still_match() {
    for quote in [
        "Die Energieerhaltung  ist\ndamit",
        "Wir finden keinen Hinweis",
        "g = 9,81 m/s2",
        "g = 9,81 m/s\u{b2}",
        "Die Ener-\ngieerhaltung",
    ] {
        verify(quote, "de").unwrap_or_else(|e| panic!("{quote:?}: {e}"));
    }
}

#[test]
fn composed_and_decomposed_accents_match() {
    let decomposed_source = "Die Caf\u{65}\u{301}s";
    let composed_quote = QuoteSubmission {
        text: "Die Caf\u{e9}s",
        language: "de",
    };
    verify_quote(decomposed_source, "de", &composed_quote, &context()).unwrap();
    let composed_source = "Die Caf\u{e9}s";
    let decomposed_quote = QuoteSubmission {
        text: "Die Caf\u{65}\u{301}s",
        language: "de",
    };
    verify_quote(composed_source, "de", &decomposed_quote, &context()).unwrap();
}

#[test]
fn the_exact_text_keeps_the_source_spelling_not_the_submitted_one() {
    let found = verify("Wir finden keinen Hinweis", "de").unwrap();
    assert_eq!(found.exact_text(), "Wir \u{fb01}nden keinen Hinweis");
    assert_eq!(
        &SOURCE[found.archived_span()],
        "Wir \u{fb01}nden keinen Hinweis"
    );
}

#[test]
fn the_archived_span_covers_hyphenation_and_line_breaks_of_the_source() {
    let found = verify("Die Energieerhaltung ist damit", "de").unwrap();
    assert_eq!(found.exact_text(), "Die Ener-\ngieerhaltung ist damit");
}

#[test]
fn a_compound_hyphen_at_a_line_end_matches_with_or_without_the_break() {
    verify("Euler-Verfahren", "de").unwrap();
    // `closed-` / `form` is lowercase after the break: read as a compound it needs the hyphen.
    verify("closed-form", "de").unwrap();
    verify("closedform", "de").unwrap();
}

#[test]
fn the_normalised_span_is_the_one_quote_ids_derive_from() {
    let found = verify("Eigenschaft des Verfahrens", "de").unwrap();
    let span = found.normalized_span();
    assert_eq!(
        span.end() - span.start(),
        "Eigenschaft des Verfahrens".len() as u64
    );
    let again = verify("Eigenschaft  des\nVerfahrens", "de").unwrap();
    assert_eq!(again.normalized_span(), span, "same passage, same span");
}

#[test]
fn the_leftmost_occurrence_is_reported() {
    let source = "alpha beta. alpha beta.";
    let quote = QuoteSubmission {
        text: "alpha beta",
        language: "de",
    };
    let found = verify_quote(source, "de", &quote, &context()).unwrap();
    assert_eq!(found.archived_span(), 0..10);
}

#[test]
fn the_quote_must_be_in_the_language_of_the_source() {
    let error = verify("The step size", "en").unwrap_err();
    assert_eq!(
        error,
        QuoteError::WrongLanguage {
            expected: "de".into(),
            found: "en".into()
        }
    );
}

#[test]
fn language_codes_compare_by_primary_subtag() {
    verify("Eigenschaft des Verfahrens", "de-AT").unwrap();
    verify("Eigenschaft des Verfahrens", "DE").unwrap();
}

#[test]
fn an_empty_quote_is_rejected_before_anything_is_searched() {
    for quote in ["", "   ", "\n\u{a0}\t"] {
        assert_eq!(verify(quote, "de").unwrap_err(), QuoteError::Empty);
    }
}

#[test]
fn verification_is_recorded_by_code_with_time_device_and_version() {
    let found = verify("Eigenschaft des Verfahrens", "de").unwrap();
    assert_eq!(
        found.verified_at(),
        Timestamp::from_unix_seconds(1_700_000_000)
    );
    assert_eq!(found.verified_on_device(), "device-a");
    assert_eq!(found.verifier_version(), VERIFIER_VERSION);
    assert!(!VERIFIER_VERSION.is_empty());
}

#[test]
fn crlf_line_endings_in_the_source_do_not_matter() {
    let source = "erster Teil\r\nzweiter   Teil, Ge-\r\nschwindigkeit";
    let quote = QuoteSubmission {
        text: "erster Teil zweiter Teil, Geschwindigkeit",
        language: "de",
    };
    verify_quote(source, "de", &quote, &context()).unwrap();
}

// The fixtures and their manifest are the ground truth: every quote must behave as the manifest
// says when it goes through the production verifier.

#[derive(Deserialize)]
struct Manifest {
    source: Vec<ManifestSource>,
    quote: Vec<ManifestQuote>,
}

#[derive(Deserialize)]
struct ManifestSource {
    path: String,
    language: String,
}

#[derive(Deserialize)]
struct ManifestQuote {
    id: String,
    source: String,
    language: String,
    expect: String,
    text: String,
}

#[test]
fn every_fixture_quote_is_verified_as_the_manifest_expects() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let manifest: Manifest =
        toml::from_str(&fs::read_to_string(root.join("manifest.toml")).unwrap()).unwrap();
    assert!(manifest.quote.len() >= 36);
    for quote in &manifest.quote {
        let source = manifest
            .source
            .iter()
            .find(|s| s.path == quote.source)
            .unwrap();
        let archived = fs::read_to_string(root.join(&source.path)).unwrap();
        let result = verify_quote(
            &archived,
            &source.language,
            &QuoteSubmission {
                text: &quote.text,
                language: &quote.language,
            },
            &context(),
        );
        match quote.expect.as_str() {
            "exact" | "normalised" => {
                let found = result.unwrap_or_else(|e| panic!("{}: {e}", quote.id));
                let located = &archived[found.archived_span()];
                assert_eq!(located, found.exact_text(), "{}", quote.id);
                if quote.expect == "exact" {
                    assert_eq!(located, quote.text, "{}", quote.id);
                } else {
                    assert_ne!(located, quote.text, "{}", quote.id);
                }
            }
            "not_found" => assert_eq!(result.unwrap_err(), QuoteError::NotFound, "{}", quote.id),
            "wrong_language" => assert!(
                matches!(result, Err(QuoteError::WrongLanguage { .. })),
                "{}",
                quote.id
            ),
            other => panic!("{}: unknown expectation {other}", quote.id),
        }
    }
}
