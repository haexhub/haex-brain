//! A quote prepared for validation: the reading form of its text (hyphenation joined,
//! superscripts kept) with its numbers, dates, clauses and sentences found once, in the language
//! of the quote.

use std::ops::Range;

use super::failure::ValidationFailure;
use crate::lang::text::{clauses_protecting, find_forms, sentences_protecting};
use crate::lang::{DateToken, LanguageData, Quantity, Vocabulary};
use crate::quote::{
    normalize_for_reading_with_choices, normalize_for_reading_with_mode, HyphenMode,
};

pub struct QuoteView<'a> {
    pub text: String,
    pub vocabulary: &'a Vocabulary,
    pub language: &'a LanguageData,
    pub quantities: Vec<Quantity>,
    pub dates: Vec<DateToken>,
    clauses: Vec<Range<usize>>,
    sentences: Vec<Range<usize>>,
}

impl<'a> QuoteView<'a> {
    pub fn new(
        vocabulary: &'a Vocabulary,
        language_code: &str,
        quote: &str,
    ) -> Result<Self, ValidationFailure> {
        Self::new_with_hyphen_mode(vocabulary, language_code, quote, HyphenMode::Drop)
    }

    pub fn new_with_hyphen_mode(
        vocabulary: &'a Vocabulary,
        language_code: &str,
        quote: &str,
        hyphen_mode: HyphenMode,
    ) -> Result<Self, ValidationFailure> {
        Self::new_with_hyphen_choices(vocabulary, language_code, quote, &[], Some(hyphen_mode))
    }

    pub fn new_with_hyphen_choices(
        vocabulary: &'a Vocabulary,
        language_code: &str,
        quote: &str,
        keep_hyphens: &[usize],
        mode: Option<HyphenMode>,
    ) -> Result<Self, ValidationFailure> {
        let language = vocabulary.language(language_code)?;
        let text = match mode {
            Some(mode) => normalize_for_reading_with_mode(quote, mode),
            None => normalize_for_reading_with_choices(quote, keep_hyphens),
        }
        .as_str()
        .to_owned();
        let quantities = vocabulary.scan_quantities(language_code, &text)?;
        let dates = vocabulary.scan_dates(language_code, &text)?;
        let protected: Vec<Range<usize>> = dates.iter().map(|d| d.start..d.end).collect();
        let clauses = clauses_protecting(&text, &language.sentences, &protected);
        let sentences = sentences_protecting(&text, &language.sentences, &protected);
        Ok(Self {
            text,
            vocabulary,
            language,
            quantities,
            dates,
            clauses,
            sentences,
        })
    }

    fn containing(ranges: &[Range<usize>], pos: usize) -> Range<usize> {
        ranges
            .iter()
            .find(|range| range.start <= pos && pos <= range.end)
            .or_else(|| ranges.last())
            .cloned()
            .unwrap_or(0..0)
    }

    pub fn clause_of(&self, pos: usize) -> Range<usize> {
        Self::containing(&self.clauses, pos)
    }

    pub fn sentence_of(&self, pos: usize) -> Range<usize> {
        Self::containing(&self.sentences, pos)
    }

    /// Where the words of `phrase` occur in the quote, as whole words in any letter case.
    pub fn phrase(&self, phrase: &str) -> Vec<Range<usize>> {
        find_forms(
            &self.text,
            &[(phrase.to_owned(), ())],
            &self.language.sentences,
        )
        .into_iter()
        .map(|hit| hit.start..hit.end)
        .collect()
    }
}
