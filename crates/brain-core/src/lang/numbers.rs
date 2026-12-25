//! Number notation of one language (data: `data/vocab/<lang>/numbers.toml`).

use serde::Deserialize;

use crate::quote::is_fraction;

#[cfg(test)]
#[path = "numbers_tests.rs"]
mod numbers_tests;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberFormat {
    pub decimal_separator: char,
    pub group_separators: Vec<char>,
    pub minus_signs: Vec<char>,
    pub exponent_markers: Vec<char>,
    pub times_signs: Vec<char>,
    /// Unit symbols that are also words of the language, such as `in`.
    #[serde(default)]
    pub unit_homographs: Vec<String>,
    /// Words after which such a symbol is the unit all the same: "5 in long", "8 in x 10 in".
    #[serde(default)]
    pub words_after_homograph: Vec<String>,
    /// Words that go on with the sentence after a number, such as `at`, and are no unknown unit.
    #[serde(default)]
    pub words_after_number: Vec<String>,
    /// Endings of an ordinal number, such as `rd` in "March 3rd".
    #[serde(default)]
    pub ordinal_suffixes: Vec<String>,
    /// The word between a day and its month, such as `of` in "the 3rd of March".
    #[serde(default)]
    pub day_month_link: Option<String>,
}

impl NumberFormat {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.group_separators.contains(&self.decimal_separator) {
            return Err("the decimal separator is also a group separator".into());
        }
        if self.minus_signs.contains(&self.decimal_separator) {
            return Err("the decimal separator is also a minus sign".into());
        }
        if self.minus_signs.is_empty() {
            return Err("minus_signs must not be empty".into());
        }
        if self.exponent_markers.is_empty() {
            return Err("exponent_markers must not be empty".into());
        }
        Ok(())
    }
}

/// A number found in a text. `start..end` are byte offsets of the text it was read from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumberToken {
    pub value: f64,
    pub start: usize,
    pub end: usize,
}

/// Superscript digits and the superscript minus, which write the exponent of "10\u{b3}".
pub(crate) fn superscript(c: char) -> Option<char> {
    Some(match c {
        '\u{2070}' => '0',
        '\u{b9}' => '1',
        '\u{b2}' => '2',
        '\u{b3}' => '3',
        '\u{2074}'..='\u{2079}' => char::from_digit(c as u32 - 0x2070, 10)?,
        '\u{207b}' => '-',
        _ => return None,
    })
}

/// Set for a minus sign now and then, but first of all the dash of a range.
const EN_DASH: char = '\u{2013}';

struct Cursor<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<char> {
        self.text[self.pos..].chars().next()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.text[self.pos..].chars().nth(offset)
    }

    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.pos += c.len_utf8();
        }
    }

    fn digits(&mut self, out: &mut String) -> usize {
        let mut count = 0;
        while let Some(c) = self.peek().filter(char::is_ascii_digit) {
            out.push(c);
            self.bump();
            count += 1;
        }
        count
    }

    /// Whether exactly `n` ASCII digits follow `skip` characters and no further digit after them.
    fn exactly_digits_after(&self, skip: usize, n: usize) -> bool {
        let rest = self.text[self.pos..].chars().skip(skip);
        let mut count = 0;
        for c in rest {
            if c.is_ascii_digit() {
                count += 1;
            } else {
                break;
            }
        }
        count == n
    }
}

/// Whether what follows the digits read changes their value: an exponent or a fraction.
fn goes_on(rest: &str) -> bool {
    let glued = rest.chars().next();
    let next = rest.trim_start().chars().next();
    glued.is_some_and(|c| superscript(c).is_some() || c == '\u{2044}')
        || next.is_some_and(is_fraction)
}

impl NumberFormat {
    /// Every number in `text`, in order. A group separator counts only before exactly three
    /// digits and after one to three digits; any other separator ends the number. A number with an
    /// exponent or a fraction this reader does not know is no number, never the part before it.
    pub fn scan(&self, text: &str) -> Vec<NumberToken> {
        let mut tokens = Vec::new();
        let mut pos = 0;
        while pos < text.len() {
            match self.read_at(text, pos) {
                Some(token) => {
                    pos = token.end;
                    tokens.push(token);
                }
                None => pos += text[pos..].chars().next().map_or(1, char::len_utf8),
            }
        }
        tokens
    }

    /// The value of a text that is one number and nothing else.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let trimmed = text.trim();
        let token = self.read_at(trimmed, 0)?;
        (token.end == trimmed.len()).then_some(token.value)
    }

    /// The number that starts at `start`.
    pub(super) fn read_at(&self, text: &str, start: usize) -> Option<NumberToken> {
        let mut cursor = Cursor { text, pos: start };
        let first = cursor.peek()?;
        let mut literal = String::new();
        if self.minus_signs.contains(&first) {
            let before = text[..start].chars().next_back();
            let number_follows = cursor.peek_at(1).is_some_and(|c| {
                c.is_ascii_digit()
                    || (c == self.decimal_separator
                        && cursor.peek_at(2).is_some_and(|d| d.is_ascii_digit()))
            });
            // The dash of `3 –5` is that of the range `3–5`, set with a space on one side.
            let in_range = first == EN_DASH
                && text[..start]
                    .trim_end()
                    .ends_with(|c: char| c.is_ascii_digit());
            if !number_follows || in_range || before.is_some_and(char::is_alphanumeric) {
                return None;
            }
            literal.push('-');
            cursor.bump();
        } else {
            let before = text[..start].chars().next_back();
            let glued = before.is_some_and(|c| c.is_alphanumeric() || c == '\u{2044}');
            let fraction = first == self.decimal_separator
                && before != Some(self.decimal_separator)
                && cursor.peek_at(1).is_some_and(|c| c.is_ascii_digit());
            if !(first.is_ascii_digit() || fraction) || glued {
                return None;
            }
        }
        let integer_digits = cursor.digits(&mut literal);
        if integer_digits == 0 {
            if cursor.peek() != Some(self.decimal_separator)
                || !cursor.peek_at(1).is_some_and(|c| c.is_ascii_digit())
            {
                return None;
            }
            literal.push('0');
        }
        while integer_digits <= 3
            && cursor
                .peek()
                .is_some_and(|c| self.group_separators.contains(&c))
            && cursor.exactly_digits_after(1, 3)
        {
            cursor.bump();
            cursor.digits(&mut literal);
        }
        if cursor.peek() == Some(self.decimal_separator)
            && cursor.peek_at(1).is_some_and(|c| c.is_ascii_digit())
        {
            cursor.bump();
            literal.push('.');
            cursor.digits(&mut literal);
        }
        let exponent = self.read_exponent(&mut cursor);
        if let Some(exponent) = exponent {
            literal.push('e');
            literal.push_str(&exponent);
        } else if literal.trim_start_matches('-') == "10" {
            if let Some(exponent) = self.read_with(&mut cursor, Self::power) {
                literal.pop();
                literal.push('e');
                literal.push_str(&exponent);
            }
        }
        if goes_on(&text[cursor.pos..]) {
            return None;
        }
        Some(NumberToken {
            value: literal
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())?,
            start,
            end: cursor.pos,
        })
    }

    /// `e3`, `E-3`, `x 10^3` or `x 10\u{b3}` directly after the mantissa.
    fn read_exponent(&self, cursor: &mut Cursor<'_>) -> Option<String> {
        self.read_with(cursor, Self::try_exponent)
    }

    /// Runs `read`, and takes the cursor back when it finds nothing.
    fn read_with(
        &self,
        cursor: &mut Cursor<'_>,
        read: fn(&Self, &mut Cursor<'_>) -> Option<String>,
    ) -> Option<String> {
        let mark = cursor.pos;
        let result = read(self, cursor);
        if result.is_none() {
            cursor.pos = mark;
        }
        result
    }

    fn try_exponent(&self, cursor: &mut Cursor<'_>) -> Option<String> {
        let mut out = String::new();
        let next = cursor.peek()?;
        if self.exponent_markers.contains(&next) {
            cursor.bump();
            if let Some(sign) = cursor
                .peek()
                .filter(|c| *c == '+' || self.minus_signs.contains(c))
            {
                cursor.bump();
                if self.minus_signs.contains(&sign) {
                    out.push('-');
                }
            }
            return (cursor.digits(&mut out) > 0).then_some(out);
        }
        while cursor.peek().is_some_and(char::is_whitespace) {
            cursor.bump();
        }
        if !cursor.peek().is_some_and(|c| self.times_signs.contains(&c)) {
            return None;
        }
        cursor.bump();
        while cursor.peek().is_some_and(char::is_whitespace) {
            cursor.bump();
        }
        if !(cursor.peek() == Some('1') && cursor.peek_at(1) == Some('0')) {
            return None;
        }
        cursor.bump();
        cursor.bump();
        self.power(cursor)
    }

    /// The power after a base of 10: `^3` or `\u{b3}`.
    fn power(&self, cursor: &mut Cursor<'_>) -> Option<String> {
        let mut out = String::new();
        if cursor.peek() == Some('^') {
            cursor.bump();
            if let Some(sign) = cursor
                .peek()
                .filter(|c| *c == '+' || self.minus_signs.contains(c))
            {
                cursor.bump();
                if self.minus_signs.contains(&sign) {
                    out.push('-');
                }
            }
            return (cursor.digits(&mut out) > 0).then_some(out);
        }
        let mut found = false;
        while let Some(digit) = cursor.peek().and_then(superscript) {
            out.push(digit);
            cursor.bump();
            found = true;
        }
        found.then_some(out)
    }
}
