//! Mathematical expressions compared as token sequences: whitespace, multiplication signs and
//! the spelling of minus signs and powers do not matter; letters, numbers and operators do.

use std::ops::Range;

use crate::lang::numbers::superscript;
use crate::quote::normalize_for_reading;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub span: Range<usize>,
}

/// `x`, `2`, `9,81`, `π`, `(`, `^`, `-`; a multiplication sign is dropped, so `2π` and `2·π`
/// agree, and a superscript run becomes `^` and its digits.
pub fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end_of = |i: usize| chars.get(i).map_or(text.len(), |(offset, _)| *offset);
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        if c.is_whitespace() || matches!(c, '×' | '·' | '⋅' | '*') {
            i += 1;
        } else if c.is_ascii_digit() {
            let mut j = i + 1;
            while j < chars.len()
                && (chars[j].1.is_ascii_digit()
                    || (matches!(chars[j].1, '.' | ',')
                        && chars.get(j + 1).is_some_and(|(_, d)| d.is_ascii_digit())))
            {
                j += 1;
            }
            out.push(Token {
                text: text[start..end_of(j)].to_owned(),
                span: start..end_of(j),
            });
            i = j;
        } else if c.is_alphabetic() {
            let mut j = i + 1;
            while chars.get(j).is_some_and(|(_, l)| l.is_alphabetic()) {
                j += 1;
            }
            out.push(Token {
                text: text[start..end_of(j)].to_owned(),
                span: start..end_of(j),
            });
            i = j;
        } else if superscript(c).is_some() {
            let mut j = i;
            let mut digits = String::new();
            while let Some(d) = chars.get(j).and_then(|(_, s)| superscript(*s)) {
                digits.push(d);
                j += 1;
            }
            let span = start..end_of(j);
            out.push(Token {
                text: "^".into(),
                span: span.clone(),
            });
            if let Some(minus) = digits.strip_prefix('-') {
                out.push(Token {
                    text: "-".into(),
                    span: span.clone(),
                });
                digits = minus.to_owned();
            }
            out.push(Token { text: digits, span });
            i = j;
        } else {
            let folded = match c {
                '−' | '–' | '—' | '‐' | '‑' => "-".to_owned(),
                '÷' => "/".to_owned(),
                '’' | '′' => "'".to_owned(),
                other => other.to_string(),
            };
            out.push(Token {
                text: folded,
                span: start..end_of(i + 1),
            });
            i += 1;
        }
    }
    out
}

/// Where the expression occurs in `text` as a run of whole tokens. `None` for an expression
/// that has no token.
pub fn find(text: &str, expression: &str) -> Option<Vec<Range<usize>>> {
    let wanted: Vec<String> = tokens(normalize_for_reading(expression).as_str())
        .into_iter()
        .map(|t| t.text)
        .collect();
    if wanted.is_empty() {
        return None;
    }
    let have = tokens(text);
    let mut found = Vec::new();
    for i in 0..have.len().saturating_sub(wanted.len() - 1) {
        let window = &have[i..i + wanted.len()];
        let next = have.get(i + wanted.len());
        let expression_operator = |token: &Token| {
            matches!(
                token.text.as_str(),
                "=" | "+" | "-" | "/" | "^" | "×" | "*" | "÷"
            )
        };
        if window.iter().zip(&wanted).all(|(t, w)| t.text == *w)
            && !next.is_some_and(expression_operator)
            && !(i > 0 && expression_operator(&have[i - 1]))
        {
            found.push(window[0].span.start..window[wanted.len() - 1].span.end);
        }
    }
    Some(found)
}
