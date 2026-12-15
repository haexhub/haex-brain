//! Words and clauses of a text, the shared ground of term, negation and hedge matching. Nothing
//! here is specific to a language: what counts as a cue or a boundary comes from the data files
//! (boundaries through [`SentenceRules`]).

use std::cell::OnceCell;
use std::collections::HashMap;
use std::ops::Range;

use super::sentences::{BoundaryKind, SentenceRules};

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
/// form wins and matches never overlap; a form never spans a sentence boundary.
pub fn find_forms<T: Copy>(
    text: &str,
    forms: &[(String, T)],
    rules: &SentenceRules,
) -> Vec<FormMatch<T>> {
    let mut by_first: HashMap<String, Vec<(Vec<String>, T)>> = HashMap::new();
    for (form, payload) in forms {
        let tokens: Vec<String> = words(form).into_iter().map(|w| w.folded).collect();
        if let Some(first) = tokens.first().cloned() {
            by_first.entry(first).or_default().push((tokens, *payload));
        }
    }
    let text_words = words(text);
    let sentence_ranges = OnceCell::new();
    let same_sentence = |a: usize, b: usize| {
        let ranges = sentence_ranges.get_or_init(|| sentences(text, rules));
        containing(ranges, text, a) == containing(ranges, text, b)
    };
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
                        && (slice.len() == 1
                            || same_sentence(
                                slice[0].start,
                                slice.last().expect("non-empty form").start,
                            ))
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

fn split(
    text: &str,
    rules: &SentenceRules,
    break_on_comma: bool,
    protected: &[Range<usize>],
) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for boundary in rules.boundaries(text, protected) {
        if boundary.kind == BoundaryKind::Clause && !break_on_comma {
            continue;
        }
        out.push(start..boundary.mark);
        start = boundary.after_mark;
    }
    out.push(start..text.len());
    out
}

/// The clauses of a text: ranges between the paragraph, sentence and clause boundaries of the
/// language's data, each up to (not including) the mark that ends it.
pub fn clauses(text: &str, rules: &SentenceRules) -> Vec<Range<usize>> {
    split(text, rules, true, &[])
}

/// Like [`clauses`], but nothing inside a `protected` range (a date such as `12. März 2026` or
/// `March 12, 2026`) ends a clause.
pub fn clauses_protecting(
    text: &str,
    rules: &SentenceRules,
    protected: &[Range<usize>],
) -> Vec<Range<usize>> {
    split(text, rules, true, protected)
}

/// The sentences of a text: like [`clauses`], but a clause separator does not end one.
pub fn sentences(text: &str, rules: &SentenceRules) -> Vec<Range<usize>> {
    split(text, rules, false, &[])
}

/// Like [`sentences`], with `protected` ranges that no boundary falls into.
pub fn sentences_protecting(
    text: &str,
    rules: &SentenceRules,
    protected: &[Range<usize>],
) -> Vec<Range<usize>> {
    split(text, rules, false, protected)
}

fn containing(ranges: &[Range<usize>], text: &str, pos: usize) -> Range<usize> {
    ranges
        .iter()
        .find(|range| range.start <= pos && pos <= range.end)
        .or_else(|| ranges.last())
        .cloned()
        .unwrap_or(0..text.len())
}

/// The clause that contains the byte offset `pos`.
pub fn clause_range(text: &str, rules: &SentenceRules, pos: usize) -> Range<usize> {
    containing(&clauses(text, rules), text, pos)
}

/// The sentence that contains the byte offset `pos`.
pub fn sentence_range(text: &str, rules: &SentenceRules, pos: usize) -> Range<usize> {
    containing(&sentences(text, rules), text, pos)
}
