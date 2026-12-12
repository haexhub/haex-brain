//! A number with the unit and the uncertainty written next to it, as found in a quote.

use super::units::UnitTable;
use super::{NumberFormat, Vocabulary};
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
        let numbers = &self.language(language)?.numbers;
        let mut found = Vec::new();
        let mut resume = 0;
        for token in numbers.scan(text) {
            if token.start < resume {
                continue;
            }
            let mut end = token.end;
            let uncertainty = read_uncertainty(numbers, text, &mut end);
            let (unit_text, unknown_unit_text) = read_unit(self.units(), language, text, &mut end);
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
}

fn skip_spaces(text: &str, pos: usize) -> usize {
    pos + text[pos..].len() - text[pos..].trim_start().len()
}

fn read_uncertainty(numbers: &NumberFormat, text: &str, end: &mut usize) -> Option<f64> {
    let after = skip_spaces(text, *end);
    let mark = UNCERTAINTY_MARKS
        .iter()
        .find(|mark| text[after..].starts_with(**mark))?;
    let start = skip_spaces(text, after + mark.len());
    let token = numbers.scan(&text[start..]).into_iter().next()?;
    if token.start != 0 {
        return None;
    }
    *end = start + token.end;
    Some(token.value)
}

/// The unit expression after the number, including spaced compounds and excluding prose.
fn read_unit(
    units: &UnitTable,
    language: &str,
    text: &str,
    end: &mut usize,
) -> (Option<String>, Option<String>) {
    let start = skip_spaces(text, *end);
    let tail = &text[start..];
    let stop = tail
        .char_indices()
        .find(|(_, c)| matches!(c, '.' | ',' | ';' | ':' | '!' | '?'))
        .map_or(tail.len(), |(offset, _)| offset);
    let expression = &tail[..stop];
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
    if is_count_noun(language, first) {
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

fn is_count_noun(language: &str, word: &str) -> bool {
    let language = language.split('-').next().unwrap_or(language);
    let word = word.to_lowercase();
    match language {
        "de" => matches!(word.as_str(), "schritt" | "schritte" | "schritten"),
        "en" => matches!(word.as_str(), "step" | "steps"),
        _ => false,
    }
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
