use std::fs;
use std::path::PathBuf;

use serde::Deserialize;

use super::*;
use crate::error::QuoteError;
use crate::ports::Timestamp;
use crate::quote::ExtractedText;

const SOURCE: &str = "Die Ener-\ngieerhaltung ist damit eine Eigenschaft des Verfahrens.\n\
Wir \u{fb01}nden keinen Hinweis; g = 9,81\u{a0}m/s\u{b2}. Euler-\nVerfahren, closed-\nform.";

fn context() -> VerificationContext<'static> {
    VerificationContext::new(Timestamp::from_unix_seconds(1_700_000_000), "device-a")
}

fn verify(quote: &str, language: &str) -> Result<VerifiedQuote, QuoteError> {
    verify_quote(
        &ExtractedText::new(SOURCE),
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
    verify_quote(
        &ExtractedText::new(decomposed_source),
        "de",
        &composed_quote,
        &context(),
    )
    .unwrap();
    let composed_source = "Die Caf\u{e9}s";
    let decomposed_quote = QuoteSubmission {
        text: "Die Caf\u{65}\u{301}s",
        language: "de",
    };
    verify_quote(
        &ExtractedText::new(composed_source),
        "de",
        &decomposed_quote,
        &context(),
    )
    .unwrap();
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
    let found = verify_quote(&ExtractedText::new(source), "de", &quote, &context()).unwrap();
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
    verify_quote(&ExtractedText::new(source), "de", &quote, &context()).unwrap();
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
            &ExtractedText::new(&archived),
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

fn verify_in(archive: &str, quote: &str, language: &str) -> Result<VerifiedQuote, QuoteError> {
    verify_quote(
        &ExtractedText::new(archive),
        language,
        &QuoteSubmission {
            text: quote,
            language,
        },
        &context(),
    )
}

#[test]
fn quote_identity_is_one_coordinate_system_whatever_the_hyphen_reading() {
    let archive = "a-\nb X";
    let compound = verify_in(archive, "a-b", "de").unwrap();
    let joined = verify_in(archive, "ab X", "de").unwrap();
    assert_ne!(
        compound.archived_span(),
        joined.archived_span(),
        "different archived passages"
    );
    assert_ne!(
        compound.normalized_span(),
        joined.normalized_span(),
        "different passages must not share a quote identity"
    );
    let plain = verify_in(archive, "ab", "de").unwrap();
    assert_eq!(plain.archived_span(), compound.archived_span());
    assert_eq!(
        plain.normalized_span(),
        compound.normalized_span(),
        "the same archived passage keeps its identity across quote spellings"
    );
}

#[test]
fn each_line_end_hyphen_is_read_on_its_own() {
    let archive = "Ener-\ngie und closed-\nform";
    let found = verify_in(archive, "Energie und closed-form", "de").unwrap();
    assert_eq!(found.exact_text(), archive);
    verify_in(archive, "Energie und closedform", "de").unwrap();
    verify_in(archive, "Ener-gie und closed-form", "de").unwrap();
    let archive = "Ener-\ngy and closed-\nform";
    verify_in(archive, "Energy and closed-form", "en").unwrap();
}

#[test]
fn the_leftmost_occurrence_wins_over_the_other_hyphen_reading() {
    let archive = "closed-\nform ... closed-form";
    let found = verify_in(archive, "closed-form", "en").unwrap();
    assert_eq!(found.archived_span().start, 0);
    assert_eq!(found.exact_text(), "closed-\nform");
    let found = verify_in("closed-form ... closed-\nform", "closed-form", "en").unwrap();
    assert_eq!(found.archived_span(), 0..11);
}

#[test]
fn the_matched_hyphen_reading_is_carried_for_validation() {
    let archive = "The closed-\nform rate is 5 m/s.";
    let found = verify_in(archive, "The closed-form rate is 5 m/s.", "en").unwrap();
    assert_eq!(found.hyphen_mode(), HyphenMode::Keep);
    assert_eq!(found.keep_hyphens().len(), 1);
    assert_eq!(
        found.exact_text(),
        archive,
        "the archived bytes stay intact"
    );
    let found = verify_in(archive, "The closedform rate is 5 m/s.", "en").unwrap();
    assert_eq!(found.hyphen_mode(), HyphenMode::Drop);
    assert!(found.keep_hyphens().is_empty());
}

#[test]
fn a_composed_character_split_by_a_removed_soft_hyphen_still_matches() {
    let archive = "Cafe\u{ad}\u{301}";
    for mode in [HyphenMode::Drop, HyphenMode::Keep] {
        assert_eq!(
            normalize(archive, mode).as_str(),
            "Caf\u{e9}",
            "{mode:?} is NFKC and idempotent"
        );
    }
    let found = verify_in(archive, "Caf\u{e9}", "de").unwrap();
    assert_eq!(found.exact_text(), archive);
    verify_in("Caf\u{e9}", "Cafe\u{ad}\u{301}", "de").unwrap();
    verify_in("Cafe\u{200b}\u{301}", "Caf\u{e9}", "en").unwrap();
}

#[test]
fn the_normalized_text_is_the_slice_of_the_whole_normalized_text_at_the_normalized_span() {
    for (archive, quote) in [
        (SOURCE, "Energieerhaltung ist damit"),
        (SOURCE, "Wir finden keinen Hinweis; g = 9,81 m/s2."),
        // A quote ending in a line-end hyphen carries the line break; normalized alone, its
        // exact text would end in a space, in the whole text it does not.
        ("Die Ener-\ngie", "Die Ener-"),
    ] {
        let extracted = ExtractedText::new(archive);
        let found = verify_in(archive, quote, "de").unwrap();
        let span = found.normalized_span();
        assert_eq!(
            found.normalized_text(),
            &extracted.normalized().as_str()[span.start() as usize..span.end() as usize],
            "{quote}"
        );
    }
    let found = verify_in("Die Ener-\ngie", "Die Ener-", "de").unwrap();
    assert_eq!(found.exact_text(), "Die Ener-\n");
    assert_eq!(found.normalized_text(), "Die Ener-");
    assert_ne!(
        ExtractedText::new(found.exact_text()).normalized().as_str(),
        found.normalized_text()
    );
}

#[test]
fn a_quote_that_starts_or_ends_inside_a_word_or_number_is_not_found() {
    for (archive, quote) in [
        ("Der Artikel fehlt.", "Art"),
        ("Der Artikel fehlt.", "ikel fehlt"),
        ("Masse 1.5 kg", "5 kg"),
        ("Masse 1,5 kg", "Masse 1"),
        ("Masse 15 kg", "5 kg"),
        ("im Jahr 1998 gebaut", "im Jahr 199"),
        // The line-end hyphen takes the other way through the search.
        ("Ener-\ngie, 1.5 kg", "5 kg"),
    ] {
        assert_eq!(
            verify_in(archive, quote, "de").unwrap_err(),
            QuoteError::NotFound,
            "{quote:?} in {archive:?}"
        );
    }
}

#[test]
fn a_later_whole_occurrence_is_found_behind_one_inside_a_word() {
    let archive = "1.5 kg und 5 kg";
    let found = verify_in(archive, "5 kg", "de").unwrap();
    assert_eq!(found.archived_span().start, 11);
    let overlapping = verify_in("xan an an", "an an", "de").unwrap();
    assert_eq!(overlapping.archived_span(), 4..9);
}

#[test]
fn marks_that_belong_to_no_word_do_not_hide_a_quote() {
    for (archive, quote) in [
        ("Die Erde\u{b9} ist rund.", "Die Erde"),
        ("(5 kg), genau.", "5 kg"),
        ("Es sind 5. Danach", "Es sind 5"),
        ("closed-form", "form"),
        ("\u{7269}\u{7406}\u{5b66}", "\u{7269}\u{7406}"),
    ] {
        let found = verify_in(archive, quote, "de");
        assert!(found.is_ok(), "{quote:?} in {archive:?}: {found:?}");
    }
}

#[test]
fn a_raised_letter_marks_a_note_and_not_the_word() {
    for mark in ['\u{1d43}', '\u{1d47}', '\u{aa}', '\u{b2}'] {
        let archive = format!("Die Erde{mark} ist rund.");
        assert!(verify_in(&archive, "Die Erde", "de").is_ok(), "{mark}");
    }
}

#[test]
fn every_occurrence_is_found_in_one_pass() {
    for (text, needle) in [
        ("aaaa", "aa"),
        ("abababcab", "abab"),
        ("aabaaabaaab", "aabaaab"),
        ("ääöä", "ä"),
        ("ab", "abc"),
    ] {
        let expected: Vec<usize> = text
            .char_indices()
            .map(|(at, _)| at)
            .filter(|at| text[*at..].starts_with(needle))
            .collect();
        assert_eq!(occurrences(text, needle), expected, "{needle} in {text}");
    }
    let run = "a".repeat(400_000);
    assert!(verify_in(&run, &run[..200_000], "de").is_err());
}
