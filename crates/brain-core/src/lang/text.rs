//! Words and clauses of a text, the shared ground of term, negation and hedge matching. Nothing
//! here is specific to a language: what counts as a cue comes from the data files.

use std::collections::HashMap;
use std::ops::Range;

#[cfg(test)]
#[path = "text_tests.rs"]
mod text_tests;

/// A word of a text: its byte range and its case-folded form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub start: usize,
    pub end: usize,
    pub folded: String,
}

fn fold(word: &str) -> String {
    word.to_lowercase().replace('\u{2019}', "'")
}

fn is_joiner(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '-')
}

/// Words are runs of letters and digits; an apostrophe or hyphen between two of them stays part
/// of the word (`doesn't`, `closed-form`).
pub fn words(text: &str) -> Vec<Word> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].1.is_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() {
            let c = chars[i].1;
            let inner_joiner = is_joiner(c)
                && i > start
                && chars
                    .get(i + 1)
                    .is_some_and(|(_, next)| next.is_alphanumeric());
            if c.is_alphanumeric() || inner_joiner {
                i += 1;
            } else {
                break;
            }
        }
        let from = chars[start].0;
        let to = chars.get(i).map_or(text.len(), |(offset, _)| *offset);
        out.push(Word {
            start: from,
            end: to,
            folded: fold(&text[from..to]),
        });
    }
    out
}

/// A surface form found in a text, with what the form stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormMatch<T> {
    pub start: usize,
    pub end: usize,
    pub payload: T,
}

/// Finds the forms in `text` as whole words, case-insensitively. At each position the longest
/// form wins and matches never overlap.
pub fn find_forms<T: Copy>(text: &str, forms: &[(String, T)]) -> Vec<FormMatch<T>> {
    let mut by_first: HashMap<String, Vec<(Vec<String>, T)>> = HashMap::new();
    for (form, payload) in forms {
        let tokens: Vec<String> = words(form).into_iter().map(|w| w.folded).collect();
        if let Some(first) = tokens.first().cloned() {
            by_first.entry(first).or_default().push((tokens, *payload));
        }
    }
    let text_words = words(text);
    let mut hits = Vec::new();
    let mut i = 0;
    while i < text_words.len() {
        let best = by_first
            .get(&text_words[i].folded)
            .into_iter()
            .flatten()
            .filter(|(tokens, _)| {
                text_words.get(i..i + tokens.len()).is_some_and(|slice| {
                    slice.iter().zip(tokens).all(|(w, t)| w.folded == *t)
                        && sentence_range(text, slice[0].start)
                            == sentence_range(text, slice.last().expect("non-empty form").start)
                })
            })
            .max_by_key(|(tokens, _)| tokens.len());
        match best {
            Some((tokens, payload)) => {
                let last = i + tokens.len() - 1;
                hits.push(FormMatch {
                    start: text_words[i].start,
                    end: text_words[last].end,
                    payload: *payload,
                });
                i = last + 1;
            }
            None => i += 1,
        }
    }
    hits
}

/// Quotation marks and brackets that close a sentence together with its final punctuation.
const CLOSERS: [char; 10] = ['"', '\'', '”', '’', '“', '‘', '»', ')', ']', '}'];

fn ends_sentence(rest: &str) -> bool {
    let rest = rest.trim_start_matches(CLOSERS);
    match rest.chars().next() {
        None => true,
        Some(c) if c.is_whitespace() => rest
            .trim_start()
            .chars()
            .next()
            .is_none_or(char::is_uppercase),
        Some(_) => false,
    }
}

fn followed_by_space_or_end(rest: &str) -> bool {
    rest.chars().next().is_none_or(char::is_whitespace)
}

fn split(text: &str, break_on_comma: bool, protected: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if protected.iter().any(|range| range.contains(&i)) {
            continue;
        }
        let rest = &text[i + c.len_utf8()..];
        let boundary = match c {
            '.' => ends_sentence(rest),
            '!' | '?' => followed_by_space_or_end(rest.trim_start_matches(CLOSERS)),
            ';' => followed_by_space_or_end(rest),
            ',' => break_on_comma && followed_by_space_or_end(rest),
            '\n' => rest.trim_start_matches([' ', '\t', '\r']).starts_with('\n'),
            _ => false,
        };
        if boundary {
            out.push(start..i);
            start = i + c.len_utf8();
        }
    }
    out.push(start..text.len());
    out
}

/// The clauses of a text. A clause ends at a sentence end (a period before a capital letter), at
/// `!`, `?`, `;` or a comma before a space, and at a blank line. A decimal mark, a thousands
/// separator and an abbreviation before a number do not end one.
pub fn clauses(text: &str) -> Vec<Range<usize>> {
    split(text, true, &[])
}

/// Like [`clauses`], but nothing inside a `protected` range (a date such as `12. März 2026` or
/// `March 12, 2026`) ends a clause.
pub fn clauses_protecting(text: &str, protected: &[Range<usize>]) -> Vec<Range<usize>> {
    split(text, true, protected)
}

/// The sentences of a text: like [`clauses`], but a comma does not end one.
pub fn sentences(text: &str) -> Vec<Range<usize>> {
    split(text, false, &[])
}

/// Like [`sentences`], with `protected` ranges that no boundary falls into.
pub fn sentences_protecting(text: &str, protected: &[Range<usize>]) -> Vec<Range<usize>> {
    split(text, false, protected)
}

fn containing(ranges: Vec<Range<usize>>, text: &str, pos: usize) -> Range<usize> {
    ranges
        .iter()
        .find(|range| range.start <= pos && pos <= range.end)
        .or_else(|| ranges.last())
        .cloned()
        .unwrap_or(0..text.len())
}

/// The clause that contains the byte offset `pos`.
pub fn clause_range(text: &str, pos: usize) -> Range<usize> {
    containing(clauses(text), text, pos)
}

/// The sentence that contains the byte offset `pos`.
pub fn sentence_range(text: &str, pos: usize) -> Range<usize> {
    containing(sentences(text), text, pos)
}
