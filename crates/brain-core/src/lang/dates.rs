//! Dates in a text. Month names come from the language data (terms of the domain `calendar`,
//! ids `month_1` to `month_12`); the rest of the notation is universal.

use regex::Regex;
use std::sync::OnceLock;

use super::{NumberFormat, Vocabulary};
use crate::claim::PartialDate;
use crate::error::LangError;

#[cfg(test)]
#[path = "dates_tests.rs"]
mod dates_tests;

/// A date found in a text, as byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateToken {
    pub date: PartialDate,
    pub start: usize,
    pub end: usize,
}

fn iso() -> &'static Regex {
    static ISO: OnceLock<Regex> = OnceLock::new();
    ISO.get_or_init(|| {
        // Keep the leading boundary as part of the match, but leave the trailing boundary for
        // the next capture so adjacent dates can share their separator.
        Regex::new(r"(?:^|[^\d-])(\d{4})-(\d{2})(?:-(\d{2}))?").expect("valid pattern")
    })
}

fn in_range(value: u32, low: u32, high: u32) -> bool {
    (low..=high).contains(&value)
}

fn valid_day(year: i32, month: u32, day: u32) -> bool {
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) => 29,
        2 => 28,
        _ => return false,
    };
    in_range(day, 1, days)
}

fn year_of(digits: &str) -> Option<i32> {
    (digits.len() == 4)
        .then(|| digits.parse().ok())
        .flatten()
        .filter(|y| (1000..=2999).contains(y))
}

/// The run of ASCII digits that ends `text`, with its start.
fn digits_before(text: &str) -> Option<(usize, &str)> {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .last()?
        .0;
    let glued = text[..start]
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric);
    (!glued).then_some((start, &text[start..]))
}

/// The run of ASCII digits that starts `text`, not followed by a letter or digit.
fn digits_after(text: &str) -> Option<&str> {
    let end = text
        .char_indices()
        .find(|(_, c)| !c.is_ascii_digit())
        .map_or(text.len(), |(i, _)| i);
    let glued = text[end..]
        .chars()
        .next()
        .is_some_and(char::is_alphanumeric);
    (end > 0 && !glued).then_some(&text[..end])
}

/// The day that ends `text` (`3`, `3.`, `3rd`, `3rd of`), with its start.
fn day_before<'a>(text: &'a str, notation: &NumberFormat) -> Option<(usize, &'a str)> {
    let text = text.trim_end();
    let text = notation
        .day_month_link
        .as_deref()
        .and_then(|link| text.strip_suffix(link))
        .filter(|rest| rest.ends_with(char::is_whitespace))
        .map_or(text, str::trim_end);
    let ordinal = notation
        .ordinal_suffixes
        .iter()
        .find_map(|suffix| text.strip_suffix(suffix.as_str()));
    let text = ordinal.or(text.strip_suffix('.')).unwrap_or(text);
    digits_before(text).filter(|(_, day)| day.len() <= 2)
}

/// The day that starts `text` (`3` or `3rd`), and what follows it.
fn day_after<'a>(text: &'a str, notation: &NumberFormat) -> Option<(&'a str, &'a str)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (day, rest) = text.split_at(digits);
    let rest = notation
        .ordinal_suffixes
        .iter()
        .find_map(|suffix| rest.strip_prefix(suffix.as_str()))
        .unwrap_or(rest);
    let glued = rest.starts_with(char::is_alphanumeric);
    ((1..=2).contains(&day.len()) && !glued).then_some((day, rest))
}

impl Vocabulary {
    /// Dates of `text` in the notation of `language`, in text order and without overlap: ISO
    /// dates, a month name with a year (and a day before or after it), and bare years.
    pub fn scan_dates(&self, language: &str, text: &str) -> Result<Vec<DateToken>, LangError> {
        let data = self.language(language)?;
        let mut found: Vec<DateToken> = Vec::new();
        for caps in iso().captures_iter(text) {
            let (year, month) = (&caps[1], caps[2].parse::<u32>().unwrap_or(0));
            let day = caps.get(3).map(|d| d.as_str().parse::<u32>().unwrap_or(0));
            let Some(year) = year_of(year) else { continue };
            let year_span = caps.get(1).expect("year capture exists");
            let end_span = caps
                .get(3)
                .unwrap_or_else(|| caps.get(2).expect("month capture exists"));
            let after = text[end_span.end()..].chars().next();
            if after.is_some_and(|c| c.is_ascii_digit() || c == '-')
                || !in_range(month, 1, 12)
                || day.is_some_and(|d| !valid_day(year, month, d))
            {
                continue;
            }
            found.push(DateToken {
                date: PartialDate {
                    year,
                    month: u8::try_from(month).ok(),
                    day: day.and_then(|d| u8::try_from(d).ok()),
                },
                start: year_span.start(),
                end: end_span.end(),
            });
        }
        for hit in data.terms.find_in(text, &data.sentences) {
            let Some(month) = hit
                .id
                .strip_prefix("month_")
                .and_then(|m| m.parse::<u8>().ok())
            else {
                continue;
            };
            let day_before = day_before(&text[..hit.start], &data.numbers);
            let after = text[hit.end..].trim_start();
            let after_start = text.len() - after.len();
            let token = if let Some((day_start, day)) = day_before {
                digits_after(after)
                    .and_then(year_of)
                    .map(|year| (day_start, Some(day), year, after_start + 4))
            } else if let Some(year) = digits_after(after).and_then(year_of) {
                Some((hit.start, None, year, after_start + 4))
            } else {
                day_after(after, &data.numbers).and_then(|(day, rest)| {
                    let rest = rest.trim_start_matches(',').trim_start();
                    let year = digits_after(rest).and_then(year_of)?;
                    Some((hit.start, Some(day), year, text.len() - rest.len() + 4))
                })
            };
            let Some((start, day, year, end)) = token else {
                continue;
            };
            let day = day.and_then(|d| d.parse::<u8>().ok());
            if day.is_some_and(|d| !valid_day(year, u32::from(month), u32::from(d))) {
                continue;
            }
            found.push(DateToken {
                date: PartialDate {
                    year,
                    month: Some(month),
                    day,
                },
                start,
                end,
            });
        }
        let quantities = self.scan_quantities(language, text)?;
        for token in data.numbers.scan(text) {
            let literal = &text[token.start..token.end];
            let joined = |c: Option<char>| c.is_some_and(|c| matches!(c, '-' | '/'));
            let after = text[token.end..].chars();
            let part_of_a_longer_notation = joined(after.clone().next())
                && after.clone().nth(1).is_some_and(|c| c.is_ascii_digit())
                || joined(text[..token.start].chars().next_back());
            let bare = year_of(literal).filter(|_| {
                literal.bytes().all(|b| b.is_ascii_digit())
                    && !part_of_a_longer_notation
                    && !quantities.iter().any(|quantity| {
                        quantity.start == token.start && quantity.unit_text.is_some()
                    })
            });
            if let Some(year) = bare {
                found.push(DateToken {
                    date: PartialDate {
                        year,
                        month: None,
                        day: None,
                    },
                    start: token.start,
                    end: token.end,
                });
            }
        }
        found.sort_by_key(|t| (t.start, std::cmp::Reverse(t.end)));
        let mut kept: Vec<DateToken> = Vec::new();
        for token in found {
            if kept.last().is_none_or(|last| token.start >= last.end) {
                kept.push(token);
            }
        }
        Ok(kept)
    }
}
