//! Language data: number notation, units, negation, hedges, controlled terms and sentence
//! boundaries, read from TOML
//! into typed rules. The crate does no file access; the text comes from the embedded data
//! ([`Vocabulary::builtin`]) or from the host ([`Vocabulary::from_sources`]). A language the
//! data does not know is an error, never a default.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;

use crate::error::LangError;

mod dates;
mod embedded;
pub mod hedge;
pub mod negation;
pub mod numbers;
mod quantity;
pub mod sentences;
pub mod terms;
pub mod text;
pub mod units;

pub use dates::DateToken;
pub use hedge::{BoundRelation, HedgeCue, HedgeKind, HedgeMatch, HedgeRules, NeutralPhrase};
pub use negation::{NegationCue, NegationRules};
pub use numbers::{NumberFormat, NumberToken};
pub use quantity::Quantity;
pub use sentences::{Boundary, BoundaryKind, SentenceRules};
pub use terms::{Term, TermMatch, TermTable};
pub use units::{ParsedUnit, Prefix, UnitDef, UnitTable};

#[cfg(test)]
mod mod_tests;

/// The TOML text of one language, one entry per data file. `None` is a missing file.
#[derive(Debug, Clone, Copy)]
pub struct LanguageSources<'a> {
    pub code: &'a str,
    pub numbers: Option<&'a str>,
    pub negation: Option<&'a str>,
    pub hedge: Option<&'a str>,
    pub terms: Option<&'a str>,
    pub sentences: Option<&'a str>,
}

/// Everything the data says about one language.
#[derive(Debug, Clone, PartialEq)]
pub struct LanguageData {
    pub code: String,
    pub numbers: NumberFormat,
    pub negation: NegationRules,
    pub hedges: HedgeRules,
    pub terms: TermTable,
    pub sentences: SentenceRules,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Vocabulary {
    units: UnitTable,
    languages: BTreeMap<String, LanguageData>,
}

impl Vocabulary {
    /// The data under `data/vocab` that ships with the crate.
    pub fn builtin() -> Result<Self, LangError> {
        Self::from_sources(embedded::UNITS, &embedded::LANGUAGES)
    }

    pub fn from_sources(units: &str, languages: &[LanguageSources<'_>]) -> Result<Self, LangError> {
        let units: UnitTable = parse("units.toml", units, UnitTable::validate)?;
        let mut loaded = BTreeMap::new();
        for sources in languages {
            let data = load_language(sources)?;
            if loaded.insert(data.code.clone(), data).is_some() {
                return Err(LangError::Invalid {
                    file: format!("{}/", sources.code),
                    reason: "language is listed twice".into(),
                });
            }
        }
        Ok(Self {
            units,
            languages: loaded,
        })
    }

    pub fn units(&self) -> &UnitTable {
        &self.units
    }

    pub fn language_codes(&self) -> Vec<&str> {
        self.languages.keys().map(String::as_str).collect()
    }

    /// Data of a language by its code; `de-DE` and `EN_us` name `de` and `en`.
    pub fn language(&self, code: &str) -> Result<&LanguageData, LangError> {
        self.languages
            .get(&primary_subtag(code))
            .ok_or_else(|| LangError::UnknownLanguage(code.to_owned()))
    }
}

pub(crate) fn primary_subtag(code: &str) -> String {
    code.split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn load_language(sources: &LanguageSources<'_>) -> Result<LanguageData, LangError> {
    let code = sources.code;
    let valid_code = (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase());
    if !valid_code {
        return Err(LangError::Invalid {
            file: format!("{code}/"),
            reason: "a language code is two or three lowercase letters".into(),
        });
    }
    let file = |name: &'static str, text: Option<&str>| {
        text.map(|text| (format!("{code}/{name}"), text.to_owned()))
            .ok_or_else(|| LangError::MissingFile {
                language: code.to_owned(),
                file: name,
            })
    };
    let (numbers_file, numbers) = file("numbers.toml", sources.numbers)?;
    let (negation_file, negation) = file("negation.toml", sources.negation)?;
    let (hedge_file, hedge) = file("hedge.toml", sources.hedge)?;
    let (terms_file, terms) = file("terms.toml", sources.terms)?;
    let (sentences_file, sentences) = file("sentences.toml", sources.sentences)?;
    Ok(LanguageData {
        code: code.to_owned(),
        numbers: parse(&numbers_file, &numbers, NumberFormat::validate)?,
        negation: parse(&negation_file, &negation, NegationRules::validate)?,
        hedges: parse(&hedge_file, &hedge, HedgeRules::validate)?,
        terms: parse(&terms_file, &terms, TermTable::validate)?,
        sentences: parse(&sentences_file, &sentences, SentenceRules::validate)?,
    })
}

fn parse<T: DeserializeOwned>(
    file: &str,
    text: &str,
    validate: fn(&T) -> Result<(), String>,
) -> Result<T, LangError> {
    let value: T = toml::from_str(text).map_err(|e| LangError::Parse {
        file: file.to_owned(),
        message: e.to_string(),
    })?;
    validate(&value).map_err(|reason| LangError::Invalid {
        file: file.to_owned(),
        reason,
    })?;
    Ok(value)
}
