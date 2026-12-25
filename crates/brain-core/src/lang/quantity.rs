//! A number with the unit and the uncertainty written next to it, as found in a quote.

use super::units::UnitTable;
use super::{LanguageData, NumberFormat, Vocabulary};
use crate::error::LangError;

#[cfg(test)]
#[path = "quantity_tests.rs"]
mod quantity_tests;

/// A number in a text with what stands next to it. `start..end` are byte offsets and cover the
/// number, its uncertainty and its unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub uncertainty: Option<f64>,
    /// The unit as written, when what follows the number is a unit of the table.
    pub unit_text: Option<String>,
    /// An adjacent unit-like token that is not in the vocabulary.
    pub unknown_unit_text: Option<String>,
    pub start: usize,
    pub end: usize,
}

/// Plus-minus signs, as universal as the digits.
const UNCERTAINTY_MARKS: [&str; 4] = ["±", "+/-", "+/\u{2212}", "+-"];

impl Vocabulary {
    /// Every number of `text` in the notation of `language`, with unit and uncertainty.
    pub fn scan_quantities(&self, language: &str, text: &str) -> Result<Vec<Quantity>, LangError> {
        let data = self.language(language)?;
        let numbers = &data.numbers;
        let mut found = Vec::new();
        let mut resume = 0;
        for token in numbers.scan(text) {
            if token.start < resume {
                continue;
            }
            let mut end = token.end;
            let mut uncertainty = read_uncertainty(numbers, text, &mut end);
            let (unit_text, unknown_unit_text) = read_unit(self.units(), data, text, &mut end);
            if let (None, Some(unit)) = (uncertainty, &unit_text) {
                uncertainty = self.uncertainty_after_unit(data, unit, text, &mut end);
            }
            resume = end;
            found.push(Quantity {
                value: token.value,
                uncertainty,
                unit_text,
                unknown_unit_text,
                start: token.start,
                end,
            });
        }
        Ok(found)
    }

    /// The uncertainty of `1.50 kg ± 0.02 kg` or `1.50 kg ± 0.02`. One in another unit is not
    /// read: it would be compared in the unit of the value.
    fn uncertainty_after_unit(
        &self,
        data: &LanguageData,
        unit: &str,
        text: &str,
        end: &mut usize,
    ) -> Option<f64> {
        let mut after = *end;
        let uncertainty = read_uncertainty(&data.numbers, text, &mut after)?;
        let mut after_unit = after;
        match read_unit(self.units(), data, text, &mut after_unit) {
            (Some(repeated), _) if self.units().parse(&repeated) == self.units().parse(unit) => {
                after = after_unit;
            }
            (None, None) => {}
            (None, Some(word)) if data.numbers.words_after_number.contains(&word) => {}
            // Another unit, or a word that may be one: `± 20 oz` is not `± 20 kg`.
            _ => return None,
        }
        *end = after;
        Some(uncertainty)
    }
}

/// The longest stretch after a number that is read as its unit. Each word boundary in it is
/// tried, so without a bound a long text costs the square of its length for every number.
const MAX_UNIT_BYTES: usize = 64;

fn skip_spaces(text: &str, pos: usize) -> usize {
    pos + text[pos..].len() - text[pos..].trim_start().len()
}

fn read_uncertainty(numbers: &NumberFormat, text: &str, end: &mut usize) -> Option<f64> {
    let after = skip_spaces(text, *end);
    let mark = UNCERTAINTY_MARKS
        .iter()
        .find(|mark| text[after..].starts_with(**mark))?;
    let start = skip_spaces(text, after + mark.len());
    let token = numbers.read_at(&text[start..], 0)?;
    *end = start + token.end;
    Some(token.value)
}

/// The unit expression after the number, including spaced compounds and excluding prose.
fn read_unit(
    units: &UnitTable,
    data: &LanguageData,
    text: &str,
    end: &mut usize,
) -> (Option<String>, Option<String>) {
    let start = skip_spaces(text, *end);
    let expression = unit_stretch(&text[start..], &data.numbers);
    let mut best: Option<(usize, &str)> = None;
    for (offset, c) in expression.char_indices() {
        if !c.is_whitespace() && offset != 0 {
            continue;
        }
        let candidate = expression[..offset].trim_end();
        let candidate = trim_unmatched_closers(candidate);
        if !candidate.is_empty() && units.parse(candidate).is_some() {
            best = Some((candidate.len(), candidate));
        }
    }
    let candidate = trim_unmatched_closers(expression.trim_end());
    if !candidate.is_empty() && units.parse(candidate).is_some() {
        best = Some((candidate.len(), candidate));
    }
    if let Some((length, candidate)) = best {
        *end = start + length;
        return (Some(candidate.to_owned()), None);
    }
    let first = expression
        .split_whitespace()
        .next()
        .map(trim_unmatched_closers)
        .unwrap_or_default();
    // Counts such as “1,000 steps” are bare numbers, not unknown physical units. Keep the
    // number available to dimensionless claims and out of the competition for measured units.
    if data.terms.find("count_noun").is_some_and(|count_noun| {
        count_noun
            .forms
            .iter()
            .any(|form| first.eq_ignore_ascii_case(form))
    }) {
        return (None, None);
    }
    if first
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || matches!(c, '°' | '%' | 'µ' | 'μ'))
    {
        *end = start + first.len();
        (None, Some(first.to_owned()))
    } else {
        (None, None)
    }
}

/// The start of `text` a unit can take up: up to the next punctuation mark, at most
/// [`MAX_UNIT_BYTES`] of whole words, and nothing from a homograph on that further words follow.
fn unit_stretch<'a>(text: &'a str, numbers: &NumberFormat) -> &'a str {
    let ends_unit = |c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?');
    let mut end = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        if let Some(stop) = word.find(ends_unit) {
            let after = end + stop;
            return &text[..if end > 0 && after > MAX_UNIT_BYTES {
                end
            } else {
                after
            }];
        }
        let after = end + word.len();
        // `in / s` goes on as a unit, and `in (30 cm)` gives another one.
        let after_unit = |c: char| matches!(c, '/' | '·' | '⋅' | '*' | '×' | '(' | '[');
        let is_word = || {
            let next = text[after..].trim_start_matches(|c: char| {
                !c.is_alphanumeric() && !ends_unit(c) && !after_unit(c)
            });
            let next = next.split(|c: char| !c.is_alphanumeric()).next();
            next.is_some_and(|next| {
                !next.is_empty()
                    && !numbers
                        .words_after_homograph
                        .iter()
                        .any(|word| word == next)
            })
        };
        let is_word = numbers.unit_homographs.iter().any(|h| h == word.trim_end()) && is_word();
        if is_word || (end > 0 && after > MAX_UNIT_BYTES) {
            break;
        }
        end = after;
    }
    &text[..end]
}

fn trim_unmatched_closers(mut text: &str) -> &str {
    loop {
        let trimmed = text.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        let unmatched = trimmed.ends_with(')')
            && trimmed.matches('(').count() < trimmed.matches(')').count()
            || trimmed.ends_with(']')
                && trimmed.matches('[').count() < trimmed.matches(']').count();
        if unmatched {
            text = &trimmed[..trimmed.len() - 1];
        } else {
            return trimmed;
        }
    }
}
