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

/// The comparable form of an expression: its tokens, so that two expressions have the same form
/// exactly when the validator takes them for the same expression.
pub fn canonical(expression: &str) -> String {
    tokens(normalize_for_reading(expression).as_str())
        .into_iter()
        .map(|t| format!("{}:{}", t.text.len(), t.text))
        .collect()
}

const MULTIPLICATION_SIGNS: [char; 4] = ['×', '·', '⋅', '*'];

fn expression_operator(token: &Token) -> bool {
    matches!(
        token.text.as_str(),
        "=" | "+" | "-" | "/" | "^" | "×" | "*" | "÷" | "±" | "<" | ">" | "≤" | "≥" | "≠" | "≈"
    )
}

/// Whether the expression goes on across `gap` with `token` (the dropped multiplication sign, or
/// a factor that is written without a space: `2π`, `m(x)`).
fn continues(gap: &str, token: &Token, token_first: bool) -> bool {
    let sign = gap.trim();
    if sign.chars().count() == 1 && sign.chars().all(|c| MULTIPLICATION_SIGNS.contains(&c)) {
        return true;
    }
    let edge = if token_first {
        token.text.chars().next()
    } else {
        token.text.chars().next_back()
    };
    gap.is_empty()
        && edge.is_some_and(|c| {
            c.is_alphanumeric()
                || if token_first {
                    "([√".contains(c)
                } else {
                    ")]".contains(c)
                }
        })
}

/// Where the expression occurs in `text` as a run of whole tokens that is a complete expression:
/// no operator, factor or power of the quoted expression is left outside the match. `None` for
/// an expression that has no token.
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
        if !window.iter().zip(&wanted).all(|(t, w)| t.text == *w) {
            continue;
        }
        let (first, last) = (&window[0], &window[wanted.len() - 1]);
        let open_after = have.get(i + wanted.len()).is_some_and(|next| {
            next.span.start < last.span.end
                || expression_operator(next)
                || continues(&text[last.span.end..next.span.start], next, true)
        });
        let open_before = i > 0
            && (expression_operator(&have[i - 1])
                || continues(
                    &text[have[i - 1].span.end..first.span.start],
                    &have[i - 1],
                    false,
                ));
        if !open_after && !open_before {
            found.push(first.span.start..last.span.end);
        }
    }
    Some(found)
}
