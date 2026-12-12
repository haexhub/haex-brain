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
            let unit_text = read_unit(self.units(), text, &mut end);
            resume = end;
            found.push(Quantity {
                value: token.value,
                uncertainty,
                unit_text,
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

/// The whitespace-free run after the number, without trailing punctuation, when it is a unit.
fn read_unit(units: &UnitTable, text: &str, end: &mut usize) -> Option<String> {
    let start = skip_spaces(text, *end);
    let mut depth = 0i32;
    let mut stop = text.len();
    for (offset, c) in text[start..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if c.is_whitespace() && depth <= 0 => {
                stop = start + offset;
                break;
            }
            _ => {}
        }
    }
    let mut candidate = &text[start..stop];
    loop {
        let trimmed = candidate.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        let unbalanced_close = trimmed.ends_with([')', ']'])
            && trimmed.matches('(').count() < trimmed.matches(')').count();
        if unbalanced_close {
            candidate = &trimmed[..trimmed.len() - 1];
        } else if trimmed.len() == candidate.len() {
            break;
        } else {
            candidate = trimmed;
        }
    }
    units.parse(candidate)?;
    *end = start + candidate.len();
    Some(candidate.to_owned())
}
