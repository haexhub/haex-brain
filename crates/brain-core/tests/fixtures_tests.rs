//! The fixtures under `tests/fixtures` must say what their manifest says, otherwise every later
//! quote and validator test built on them would test the wrong thing. The manifest is the ground
//! truth; the checks run every quote through the production verifier.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use brain_core::error::QuoteError;
use brain_core::ports::Timestamp;
use brain_core::quote::{verify_quote, ExtractedText, QuoteSubmission, VerificationContext};
use serde::Deserialize;

#[derive(Deserialize)]
struct Manifest {
    source: Vec<Source>,
    quote: Vec<Quote>,
}

#[derive(Deserialize)]
struct Source {
    path: String,
    language: String,
    kind: String,
}

#[derive(Deserialize)]
struct Quote {
    id: String,
    source: String,
    language: String,
    expect: String,
    variant: String,
    text: String,
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn manifest() -> Manifest {
    let text = fs::read_to_string(root().join("manifest.toml")).expect("manifest is readable");
    toml::from_str(&text).expect("manifest parses")
}

fn read(path: &str) -> String {
    fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn every_source_file_exists_and_is_not_empty() {
    for source in manifest().source {
        assert!(!read(&source.path).trim().is_empty(), "{}", source.path);
    }
}

#[test]
fn german_and_english_cover_every_kind_of_source() {
    let manifest = manifest();
    for language in ["de", "en"] {
        let kinds: BTreeSet<&str> = manifest
            .source
            .iter()
            .filter(|s| s.language == language)
            .map(|s| s.kind.as_str())
            .collect();
        for kind in [
            "university_publication",
            "reference_work",
            "tabloid",
            "text_file",
            "repository_file",
        ] {
            assert!(kinds.contains(kind), "{language} lacks {kind}");
        }
    }
}

#[test]
fn the_repository_tree_has_the_files_the_manifest_names() {
    for path in [
        "repo_tree/README.md",
        "repo_tree/docs/LIESMICH.md",
        "repo_tree/docs/CHANGELOG.md",
        "repo_tree/src/pendulum.js",
    ] {
        assert!(root().join(path).is_file(), "{path}");
    }
}

#[test]
fn quote_ids_are_unique_and_point_at_listed_sources() {
    let manifest = manifest();
    let mut ids = BTreeSet::new();
    for quote in &manifest.quote {
        assert!(
            ids.insert(quote.id.as_str()),
            "duplicate quote id {}",
            quote.id
        );
        assert!(
            manifest.source.iter().any(|s| s.path == quote.source),
            "{}",
            quote.id
        );
    }
}

#[test]
fn every_quote_behaves_as_its_expectation_says() {
    let manifest = manifest();
    let context = VerificationContext::new(Timestamp::from_unix_seconds(0), "fixture-device");
    for quote in &manifest.quote {
        let source = manifest
            .source
            .iter()
            .find(|s| s.path == quote.source)
            .unwrap();
        let raw = read(&source.path);
        let verbatim = raw.contains(&quote.text);
        let result = verify_quote(
            &ExtractedText::new(&raw),
            &source.language,
            &QuoteSubmission {
                text: &quote.text,
                language: &quote.language,
            },
            &context,
        );

        match quote.expect.as_str() {
            "exact" => {
                assert!(verbatim, "{}", quote.id);
                assert!(result.is_ok(), "{}: {result:?}", quote.id);
            }
            "normalised" => {
                assert!(!verbatim, "{}", quote.id);
                assert!(result.is_ok(), "{}: {result:?}", quote.id);
            }
            "not_found" => {
                assert!(!verbatim, "{}", quote.id);
                assert_eq!(result, Err(QuoteError::NotFound), "{}", quote.id);
            }
            "wrong_language" => {
                assert!(!verbatim, "{}", quote.id);
                assert!(
                    matches!(result, Err(QuoteError::WrongLanguage { .. })),
                    "{}: {result:?}",
                    quote.id
                );
            }
            other => panic!("{}: unknown expectation {other}", quote.id),
        }
    }
}

#[test]
fn both_languages_have_every_kind_of_quote_fixture() {
    let manifest = manifest();
    for language in ["de", "en"] {
        let variants: BTreeSet<(&str, &str)> = manifest
            .quote
            .iter()
            .filter(|q| {
                manifest
                    .source
                    .iter()
                    .any(|s| s.path == q.source && s.language == language)
            })
            .map(|q| (q.expect.as_str(), q.variant.as_str()))
            .collect();
        for wanted in [
            ("exact", "verbatim"),
            ("not_found", "one_word_changed"),
            ("not_found", "negation_dropped"),
            ("normalised", "line_break_as_space"),
            ("normalised", "line_break_hyphenation"),
            ("normalised", "no_break_space"),
            ("normalised", "ligature"),
            ("wrong_language", "translation"),
        ] {
            assert!(variants.contains(&wanted), "{language} lacks {wanted:?}");
        }
    }
}

#[test]
fn the_sources_contain_the_traps_the_quote_fixtures_rely_on() {
    for language in ["de", "en"] {
        let text = read(&format!("{language}/university_publication.txt"));
        assert!(text.contains('\u{fb01}'), "{language}: no fi ligature");
        assert!(
            text.contains("-\n"),
            "{language}: no hyphenation at a line end"
        );
        assert!(text.contains("m/s²"), "{language}: no unit");
    }
}
