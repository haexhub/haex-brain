//! The vocabulary data that ships with the crate, embedded at build time so that the pure crate
//! needs no file access. Adding a language is a new directory under `data/vocab` plus one entry
//! here.

use super::LanguageSources;

macro_rules! vocab_file {
    ($path:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/vocab/",
            $path
        ))
    };
}

pub(super) const UNITS: &str = vocab_file!("units.toml");

pub(super) const LANGUAGES: [LanguageSources<'static>; 2] = [
    LanguageSources {
        code: "de",
        numbers: Some(vocab_file!("de/numbers.toml")),
        negation: Some(vocab_file!("de/negation.toml")),
        hedge: Some(vocab_file!("de/hedge.toml")),
        terms: Some(vocab_file!("de/terms.toml")),
        sentences: Some(vocab_file!("de/sentences.toml")),
    },
    LanguageSources {
        code: "en",
        numbers: Some(vocab_file!("en/numbers.toml")),
        negation: Some(vocab_file!("en/negation.toml")),
        hedge: Some(vocab_file!("en/hedge.toml")),
        terms: Some(vocab_file!("en/terms.toml")),
        sentences: Some(vocab_file!("en/sentences.toml")),
    },
];
