//! Paragraph, sentence and clause boundaries of one language (data:
//! `data/vocab/<lang>/sentences.toml`, FR-094). This is the one implementation of boundaries in
//! the crate: the clauses and sentences of [`super::text`] and the evidence excerpt both read
//! them from here. Which marks end what, which abbreviations and ordinals end nothing, all comes
//! from the data; the code knows only that a boundary needs a mark.
//!
//! Offsets are byte offsets into the text given; every one lies on a character boundary.

use std::collections::BTreeSet;
use std::ops::Range;

use serde::Deserialize;

#[cfg(test)]
#[path = "sentences_tests.rs"]
mod sentences_tests;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentenceRules {
    /// Line breaks in a row (only spaces or tabs between them) that end a paragraph.
    pub paragraph_line_breaks: usize,
    /// Whether a mark needs whitespace or the end of the text after it to end anything.
    pub marks_need_space: bool,
    /// Marks that end a sentence.
    pub terminators: Vec<char>,
    /// Marks that end a sentence only before an uppercase letter or the end of the text.
    pub capital_terminators: Vec<char>,
    /// Marks that end a clause but not a sentence.
    pub clause_separators: Vec<char>,
    /// Marks that close a sentence together with its final punctuation.
    pub closers: Vec<char>,
    /// Marks that may open a sentence before its first letter.
    pub opening_marks: Vec<char>,
    /// Abbreviations whose marks end no sentence; parts are separated by spaces.
    pub abbreviations: Vec<String>,
    /// Words that, after a number and a mark, make the number an ordinal.
    pub ordinal_followers: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BoundaryKind {
    Paragraph,
    Sentence,
    Clause,
}

/// A boundary in a text. `mark` is the byte offset of the character that makes it (for a
/// paragraph, the first line break of the break); `after_mark` follows that character; `end`
/// follows what still belongs to the text before the boundary (the mark and its closing marks,
/// or nothing for a paragraph break).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Boundary {
    pub kind: BoundaryKind,
    pub mark: usize,
    pub after_mark: usize,
    pub end: usize,
}

const HORIZONTAL: [char; 3] = [' ', '\t', '\r'];
/// Longest token an abbreviation part or an ordinal can be; longer tokens are never compared.
const MAX_TOKEN_BYTES: usize = 64;

/// `ranges` in order with the overlapping ones joined, so that a position is looked up by
/// bisection and a text with thousands of them stays linear.
fn merged(ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut sorted: Vec<Range<usize>> =
        ranges.iter().filter(|r| r.start < r.end).cloned().collect();
    sorted.sort_by_key(|range| range.start);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(sorted.len());
    for range in sorted {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

fn is_protected(merged: &[Range<usize>], at: usize) -> bool {
    let after = merged.partition_point(|range| range.start <= at);
    after > 0 && merged[after - 1].end > at
}

impl SentenceRules {
    /// Every paragraph, sentence and clause boundary of `text`, in order. Nothing inside a
    /// `protected` range (a date such as `12. März 2026`) is a boundary.
    pub fn boundaries(&self, text: &str, protected: &[Range<usize>]) -> Vec<Boundary> {
        let abbreviations = self.abbreviation_keys();
        let max_parts = self.max_abbreviation_parts();
        let protected = merged(protected);
        let mut out = Vec::new();
        let mut skip_until = 0;
        for (i, c) in text.char_indices() {
            if i < skip_until || is_protected(&protected, i) {
                continue;
            }
            let after_mark = i + c.len_utf8();
            if c == '\n' {
                if let Some(run_end) = self.paragraph_break(text, i) {
                    out.push(Boundary {
                        kind: BoundaryKind::Paragraph,
                        mark: i,
                        after_mark,
                        end: i,
                    });
                    skip_until = run_end;
                }
                continue;
            }
            let rest = &text[after_mark..];
            let terminator = self.terminators.contains(&c);
            let (kind, end) = if terminator || self.capital_terminators.contains(&c) {
                let closed = trim_markdown_closers(rest.trim_start_matches(&self.closers[..]));
                let ends_sentence = if terminator {
                    self.ends_after(closed)
                } else {
                    self.ends_before_capital(closed)
                        && !self.in_abbreviation(text, i, &abbreviations, max_parts)
                        && !self.is_ordinal(text, i)
                };
                if !ends_sentence {
                    continue;
                }
                (BoundaryKind::Sentence, text.len() - closed.len())
            } else if self.clause_separators.contains(&c) && self.ends_after(rest) {
                (BoundaryKind::Clause, after_mark)
            } else {
                continue;
            };
            out.push(Boundary {
                kind,
                mark: i,
                after_mark,
                end,
            });
        }
        out
    }

    /// The paragraphs of `text`, without the whitespace around them; empty ones are left out.
    /// Only line breaks are looked at, so this is cheap on a long text.
    pub fn paragraphs(&self, text: &str) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut start = 0;
        let mut skip_until = 0;
        for (i, _) in text.match_indices('\n') {
            if i < skip_until {
                continue;
            }
            if let Some(run_end) = self.paragraph_break(text, i) {
                push_trimmed(&mut out, text, start..i);
                start = run_end;
                skip_until = run_end;
            }
        }
        push_trimmed(&mut out, text, start..text.len());
        out
    }

    /// The sentences of `text`, each with its final mark and closing marks and without the
    /// whitespace around it. A paragraph break ends a sentence too; empty ones are left out.
    pub fn sentence_spans(&self, text: &str) -> Vec<Range<usize>> {
        self.sentence_spans_around(text, &[])
    }

    /// [`Self::sentence_spans`], where no sentence ends inside a `protected` range (a link, a
    /// code span or a reference that a mark must not cut).
    pub fn sentence_spans_around(
        &self,
        text: &str,
        protected: &[Range<usize>],
    ) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut start = 0;
        for boundary in self.boundaries(text, protected) {
            if boundary.kind == BoundaryKind::Clause {
                continue;
            }
            // German sentence rules may absorb closing punctuation after the terminator. The
            // terminator itself can be outside a protected range while the adjusted endpoint
            // falls inside it, so validate the endpoint that will actually be used.
            if protected
                .iter()
                .any(|range| range.start < boundary.end && boundary.end < range.end)
            {
                continue;
            }
            let end = markdown_closer_end(text, boundary.end);
            push_trimmed(&mut out, text, start..end);
            start = end.max(boundary.after_mark);
        }
        push_trimmed(&mut out, text, start..text.len());
        out
    }

    /// When the line break at `i` starts a run of at least `paragraph_line_breaks` breaks, the
    /// offset after the run's last break.
    fn paragraph_break(&self, text: &str, i: usize) -> Option<usize> {
        let mut breaks = 0;
        let mut run_end = i;
        for (offset, c) in text[i..].char_indices() {
            match c {
                '\n' => {
                    breaks += 1;
                    run_end = i + offset + 1;
                }
                c if HORIZONTAL.contains(&c) => {}
                _ => break,
            }
        }
        (breaks >= self.paragraph_line_breaks).then_some(run_end)
    }

    fn ends_after(&self, rest: &str) -> bool {
        !self.marks_need_space || rest.chars().next().is_none_or(char::is_whitespace)
    }

    fn ends_before_capital(&self, closed: &str) -> bool {
        match closed.chars().next() {
            None => true,
            Some(c) if !c.is_whitespace() && self.marks_need_space => false,
            Some(_) => closed
                .trim_start()
                .trim_start_matches(&self.opening_marks[..])
                .chars()
                .next()
                .is_none_or(char::is_uppercase),
        }
    }

    /// Abbreviations without their spaces, each also with its first letter in uppercase.
    fn abbreviation_keys(&self) -> BTreeSet<String> {
        let mut keys = BTreeSet::new();
        for form in &self.abbreviations {
            let key: String = form.split_whitespace().collect();
            let mut chars = key.chars();
            if let Some(first) = chars.next() {
                keys.insert(first.to_uppercase().chain(chars).collect());
            }
            keys.insert(key);
        }
        keys
    }

    fn max_abbreviation_parts(&self) -> usize {
        self.abbreviations
            .iter()
            .map(|form| form.split_whitespace().count())
            .max()
            .unwrap_or(0)
    }

    /// Whether the mark at `i` lies in an abbreviation: some run of whitespace-separated tokens
    /// around it, joined without the whitespace and stripped of leading punctuation and trailing
    /// closing marks, is an abbreviation.
    fn in_abbreviation(
        &self,
        text: &str,
        i: usize,
        keys: &BTreeSet<String>,
        max_parts: usize,
    ) -> bool {
        if max_parts == 0 {
            return false;
        }
        let Some(tokens) = tokens_around(self, text, i, max_parts - 1) else {
            return false;
        };
        let at = tokens.at;
        for first in at.saturating_sub(max_parts - 1)..=at {
            for last in at..tokens.list.len().min(first + max_parts) {
                let joined: String = tokens.list[first..=last].concat();
                let joined = joined
                    .trim_start_matches(|c: char| !c.is_alphanumeric())
                    .trim_end_matches(&self.closers[..]);
                if keys.contains(joined) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether the mark at `i` closes a number that the next word makes an ordinal.
    fn is_ordinal(&self, text: &str, i: usize) -> bool {
        if self.ordinal_followers.is_empty() {
            return false;
        }
        let Some(tokens) = tokens_around(self, text, i, 1) else {
            return false;
        };
        let number = tokens.list[tokens.at]
            .trim_start_matches(&self.opening_marks[..])
            .strip_suffix(|c: char| self.capital_terminators.contains(&c));
        if !number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            return false;
        }
        let Some(next) = tokens.list.get(tokens.at + 1) else {
            return false;
        };
        let word: String = next
            .trim_start_matches(&self.opening_marks[..])
            .chars()
            .take_while(|c| c.is_alphabetic())
            .collect::<String>()
            .to_lowercase();
        !word.is_empty()
            && self
                .ordinal_followers
                .iter()
                .any(|follower| follower.to_lowercase() == word)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.paragraph_line_breaks == 0 {
            return Err("paragraph_line_breaks must be at least 1".into());
        }
        if self.terminators.is_empty() && self.capital_terminators.is_empty() {
            return Err("at least one sentence terminator is required".into());
        }
        let groups = [
            ("terminators", &self.terminators),
            ("capital_terminators", &self.capital_terminators),
            ("clause_separators", &self.clause_separators),
        ];
        let mut seen = BTreeSet::new();
        for (name, marks) in groups {
            for mark in marks {
                if mark.is_whitespace() || mark.is_alphanumeric() {
                    return Err(format!("{name} holds {mark:?}, which is no mark"));
                }
                if !seen.insert(*mark) {
                    return Err(format!("{mark:?} is listed as more than one kind of mark"));
                }
            }
        }
        if let Some(mark) = self
            .closers
            .iter()
            .chain(&self.opening_marks)
            .find(|mark| mark.is_whitespace() || mark.is_alphanumeric())
        {
            return Err(format!("{mark:?} cannot open or close a sentence"));
        }
        for form in &self.abbreviations {
            let ends_with_mark = form
                .trim_end()
                .chars()
                .next_back()
                .is_some_and(|c| self.capital_terminators.contains(&c));
            if !ends_with_mark {
                return Err(format!(
                    "abbreviation {form:?} must end with a capital terminator"
                ));
            }
        }
        for word in &self.ordinal_followers {
            if word.is_empty() || !word.chars().all(char::is_alphabetic) {
                return Err(format!("ordinal follower {word:?} must be one word"));
            }
        }
        Ok(())
    }
}

/// Markdown emphasis/strike delimiters immediately after a sentence mark belong to that
/// sentence's source range. Include them so the next sentence starts after the closing markup.
fn markdown_closer_end(text: &str, mut end: usize) -> usize {
    loop {
        let rest = &text[end..];
        let closer = ["**", "__", "~~", "*", "_"]
            .into_iter()
            .find(|token| rest.starts_with(token));
        let Some(closer) = closer else { break };
        end += closer.len();
    }
    end
}

fn trim_markdown_closers(mut text: &str) -> &str {
    loop {
        let closer = ["**", "__", "~~", "*", "_"]
            .into_iter()
            .find(|token| text.starts_with(token));
        let Some(closer) = closer else { break };
        text = &text[closer.len()..];
    }
    text
}

fn push_trimmed(out: &mut Vec<Range<usize>>, text: &str, range: Range<usize>) {
    let slice = &text[range.clone()];
    let trimmed = slice.trim_start();
    let start = range.start + (slice.len() - trimmed.len());
    let end = start + trimmed.trim_end().len();
    if end > start {
        out.push(start..end);
    }
}

/// The whitespace-separated token that holds byte `i`, with up to `reach` tokens on each side.
/// Neighbours separated by a paragraph break (two line breaks) are not taken.
struct Tokens<'a> {
    list: Vec<&'a str>,
    at: usize,
}

fn tokens_around<'a>(
    rules: &SentenceRules,
    text: &'a str,
    i: usize,
    reach: usize,
) -> Option<Tokens<'a>> {
    let start = token_start(text, i)?;
    let end = token_end(text, i)?;
    let mut before = Vec::new();
    let mut cursor = start;
    while before.len() < reach {
        let gap_start = text[..cursor].trim_end().len();
        if gap_start == 0 || rules.crosses_paragraph_break(text, gap_start, cursor) {
            break;
        }
        let Some(token_start) = token_start(text, gap_start) else {
            break;
        };
        before.push(&text[token_start..gap_start]);
        cursor = token_start;
    }
    before.reverse();
    let at = before.len();
    let mut list = before;
    list.push(&text[start..end]);
    let mut cursor = end;
    while list.len() - at - 1 < reach {
        let rest = &text[cursor..];
        let token_start = cursor + (rest.len() - rest.trim_start().len());
        if token_start == text.len() || rules.crosses_paragraph_break(text, cursor, token_start) {
            break;
        }
        let Some(token_end) = token_end(text, token_start) else {
            break;
        };
        list.push(&text[token_start..token_end]);
        cursor = token_end;
    }
    Some(Tokens { list, at })
}

/// Finds a token start by looking back at most the maximum accepted token length.
fn token_start(text: &str, end: usize) -> Option<usize> {
    text[..end]
        .char_indices()
        .rev()
        .take_while(|(offset, _)| end - offset <= MAX_TOKEN_BYTES)
        .find(|(_, c)| c.is_whitespace())
        .map(|(offset, c)| offset + c.len_utf8())
        .or_else(|| (end <= MAX_TOKEN_BYTES).then_some(0))
}

/// Finds a token end by looking ahead at most the maximum accepted token length.
fn token_end(text: &str, start: usize) -> Option<usize> {
    text[start..]
        .char_indices()
        .take_while(|(offset, _)| *offset <= MAX_TOKEN_BYTES)
        .find(|(_, c)| c.is_whitespace())
        .map(|(offset, _)| start + offset)
        .or_else(|| (text.len() - start <= MAX_TOKEN_BYTES).then_some(text.len()))
}

impl SentenceRules {
    fn crosses_paragraph_break(&self, text: &str, start: usize, end: usize) -> bool {
        text[start..end]
            .match_indices('\n')
            .any(|(offset, _)| self.paragraph_break(text, start + offset).is_some())
    }
}
