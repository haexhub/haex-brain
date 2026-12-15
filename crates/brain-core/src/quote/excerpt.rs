//! The evidence excerpt of a quote (FR-094, SC-038): the smallest paragraph context that holds
//! the quote, kept within [`EXCERPT_MAX_CHARS`] so that it can synchronise to every device and
//! the validators can check the claim again from it alone (FR-095).
//!
//! The excerpt is cut from the extracted text, where paragraph and sentence boundaries are still
//! visible, and reported in the normalized text of that extraction (the text a quote's
//! normalized span refers to): its text is that normalized text between its offsets. Offsets are
//! byte offsets of the normalized text; lengths and the bound count Unicode scalar values
//! (`char`s) of the excerpt text. The excerpt also carries the slice of the extracted text it
//! came from, which keeps indentation, line breaks and the source's own characters for display
//! and storage; normalizing that slice gives the excerpt text again (data-model rule 2a).

use std::ops::Range;

use super::normalize::{ExtractedText, NormalizedText};
use crate::error::QuoteError;
use crate::ids::NormalizedSpan;
use crate::lang::SentenceRules;

#[cfg(test)]
#[path = "excerpt_tests.rs"]
mod excerpt_tests;

/// Most characters an excerpt holds unless the quote alone is longer. Fixed by the owner
/// decision of 2026-12-13; it may become a setting later.
pub const EXCERPT_MAX_CHARS: usize = 1500;

/// Which rule produced the excerpt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExcerptCut {
    /// The one paragraph that holds the quote.
    Paragraph,
    /// The whole paragraphs a quote across paragraph boundaries touches.
    Paragraphs,
    /// The longest run of whole sentences around the quote within the bound.
    Sentences,
    /// The sentences holding the quote exceed the bound: cut at words around the quote.
    Words,
    /// The quote is longer than the bound and is its own excerpt.
    QuoteOnly,
    /// A repository file: the whole lines that hold the quote.
    Lines,
}

impl ExcerptCut {
    /// The name stored with the quote.
    pub fn as_str(self) -> &'static str {
        match self {
            ExcerptCut::Paragraph => "paragraph",
            ExcerptCut::Paragraphs => "paragraphs",
            ExcerptCut::Sentences => "sentences",
            ExcerptCut::Words => "words",
            ExcerptCut::QuoteOnly => "quote_only",
            ExcerptCut::Lines => "lines",
        }
    }
}

/// The lines of a repository file that hold a quote, counted from 1, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSpan {
    pub first: usize,
    pub last: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt {
    text: String,
    original: String,
    span: NormalizedSpan,
    quote: NormalizedSpan,
    cut: ExcerptCut,
    lines: Option<LineSpan>,
}

impl Excerpt {
    /// The excerpt as normalized text; the quote's normalized text lies inside it.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The slice of the extracted text the excerpt came from: the source's own characters,
    /// indentation and line breaks. Normalized like the quote check does, it equals
    /// [`Self::text`].
    pub fn original_text(&self) -> &str {
        &self.original
    }

    /// Where the excerpt lies in the normalized text of the extraction.
    pub fn span(&self) -> NormalizedSpan {
        self.span
    }

    /// Where the quote lies in the same normalized text; always inside [`Self::span`].
    pub fn quote_span(&self) -> NormalizedSpan {
        self.quote
    }

    pub fn cut(&self) -> ExcerptCut {
        self.cut
    }

    /// For a repository file, the lines that hold the quote.
    pub fn lines(&self) -> Option<LineSpan> {
        self.lines
    }
}

/// The evidence excerpt of the quote at the normalized span `quote` of the extracted text, with
/// the paragraph and sentence boundaries of the source's language.
pub fn evidence_excerpt(
    extracted: &ExtractedText,
    quote: NormalizedSpan,
    rules: &SentenceRules,
) -> Result<Excerpt, QuoteError> {
    let extracted_text = extracted.original();
    let located = Located::new(extracted, quote)?;
    let paragraphs = rules.paragraphs(extracted_text);
    let first = paragraphs.partition_point(|p| p.end <= located.original.start);
    let after = paragraphs.partition_point(|p| p.start < located.original.end);
    if first >= after {
        return Err(QuoteError::InvalidSpan);
    }
    let region_original = paragraphs[first].start..paragraphs[after - 1].end;
    let region = located.normalized_union(region_original.clone())?;
    if located.fits(region.clone()) {
        let cut = if after - first == 1 {
            ExcerptCut::Paragraph
        } else {
            ExcerptCut::Paragraphs
        };
        return Ok(located.excerpt(region, cut, None));
    }
    if !located.fits(located.quote.clone()) {
        return Ok(located.excerpt(located.quote.clone(), ExcerptCut::QuoteOnly, None));
    }
    let offset = region_original.start;
    let sentences: Vec<Range<usize>> = rules
        .sentence_spans(&extracted_text[region_original])
        .into_iter()
        .filter_map(|s| {
            located
                .text
                .normalized_range_for_original(s.start + offset..s.end + offset)
        })
        .collect();
    let (range, cut) = located.within_sentences(&sentences);
    Ok(located.excerpt(range, cut, None))
}

/// The evidence excerpt of a quote from a repository file (FR-053): the whole lines that hold
/// it, with their numbers. Lines longer than the bound are cut at words around the quote; a
/// quote longer than the bound is its own excerpt. The line numbers are kept in every case.
pub fn repository_excerpt(
    file: &ExtractedText,
    quote: NormalizedSpan,
) -> Result<Excerpt, QuoteError> {
    let file_text = file.original();
    let located = Located::new(file, quote)?;
    let quote_original = located.original.clone();
    // A quote ending in a line-end hyphen carries the line break in its original range.
    let content_end = quote_original.start + file_text[quote_original.clone()].trim_end().len();
    let line_start = file_text[..quote_original.start]
        .rfind('\n')
        .map_or(0, |i| i + 1);
    let line_end = file_text[content_end..]
        .find('\n')
        .map_or(file_text.len(), |i| content_end + i);
    let first = file_text[..quote_original.start].matches('\n').count() + 1;
    let last = first
        + file_text[quote_original.start..content_end]
            .matches('\n')
            .count();
    let lines = Some(LineSpan { first, last });
    let region = located.normalized_union(trimmed(file_text, line_start..line_end))?;
    if located.fits(region.clone()) {
        return Ok(located.excerpt(region, ExcerptCut::Lines, lines));
    }
    if !located.fits(located.quote.clone()) {
        return Ok(located.excerpt(located.quote.clone(), ExcerptCut::QuoteOnly, lines));
    }
    let range = located.words_around(region);
    Ok(located.excerpt(range, ExcerptCut::Words, lines))
}

/// A quote located in its text: the normalized text, the quote's normalized range and the
/// original byte range it came from.
struct Located<'a> {
    extracted: &'a str,
    text: &'a NormalizedText,
    quote: Range<usize>,
    original: Range<usize>,
}

impl<'a> Located<'a> {
    fn new(extracted: &'a ExtractedText, quote: NormalizedSpan) -> Result<Self, QuoteError> {
        let text = extracted.normalized();
        let n = text.as_str();
        let start = usize::try_from(quote.start()).map_err(|_| QuoteError::InvalidSpan)?;
        let end = usize::try_from(quote.end()).map_err(|_| QuoteError::InvalidSpan)?;
        let on_text = end <= n.len() && n.is_char_boundary(start) && n.is_char_boundary(end);
        // A verified quote is trimmed. Unicode compatibility normalization can, however,
        // expand one source character into an edge space and a mark; that space belongs to the
        // quote when both normalized characters share the same source origin.
        if !on_text
            || (n[start..end].starts_with(' ') && !edge_space_shares_origin(text, start, end, true))
            || (n[start..end].ends_with(' ') && !edge_space_shares_origin(text, start, end, false))
        {
            return Err(QuoteError::InvalidSpan);
        }
        let original = text
            .original_range(start..end)
            .ok_or(QuoteError::InvalidSpan)?;
        Ok(Self {
            extracted: extracted.original(),
            text,
            quote: start..end,
            original,
        })
    }

    fn n(&self) -> &str {
        self.text.as_str()
    }

    /// The normalized range of an original range, widened to hold the quote.
    fn normalized_union(&self, original: Range<usize>) -> Result<Range<usize>, QuoteError> {
        let range = self
            .text
            .normalized_range_for_original(original)
            .ok_or(QuoteError::InvalidSpan)?;
        Ok(range.start.min(self.quote.start)..range.end.max(self.quote.end))
    }

    fn fits(&self, range: Range<usize>) -> bool {
        self.n()[range].chars().take(EXCERPT_MAX_CHARS + 1).count() <= EXCERPT_MAX_CHARS
    }

    fn chars(&self, range: Range<usize>) -> usize {
        self.n()[range].chars().count()
    }

    /// Sentences are normalized ranges in text order. The sentences that hold the quote, widened
    /// by whole sentences to the longest run within the bound; if they alone exceed it, a cut
    /// at words inside them.
    fn within_sentences(&self, sentences: &[Range<usize>]) -> (Range<usize>, ExcerptCut) {
        let q = self.quote.clone();
        let a = sentences.partition_point(|s| s.end <= q.start);
        let after = sentences.partition_point(|s| s.start < q.end);
        if a >= after {
            return (self.words_around(q), ExcerptCut::Words);
        }
        let b = after - 1;
        let core = sentences[a].start.min(q.start)..sentences[b].end.max(q.end);
        if !self.fits(core.clone()) {
            return (self.words_around(core), ExcerptCut::Words);
        }
        let start_of = |l: usize| {
            if l == a {
                core.start
            } else {
                sentences[l].start
            }
        };
        let end_of = |r: usize| if r == b { core.end } else { sentences[r].end };
        let points = sentences.iter().flat_map(|s| [s.start, s.end]);
        let counter = CharCounter::new(self.n(), points.chain([core.start, core.end]));
        let len = |l: usize, r: usize| counter.at(end_of(r)) - counter.at(start_of(l));
        let mut best = (a, b);
        let mut best_len = len(a, b);
        let mut r = b;
        while r + 1 < sentences.len() && len(a, r + 1) <= EXCERPT_MAX_CHARS {
            r += 1;
        }
        // The furthest end that fits only moves back as the start moves back.
        for l in (0..=a).rev() {
            while r > b && len(l, r) > EXCERPT_MAX_CHARS {
                r -= 1;
            }
            if len(l, r) > EXCERPT_MAX_CHARS {
                break;
            }
            if len(l, r) > best_len {
                best = (l, r);
                best_len = len(l, r);
            }
        }
        (start_of(best.0)..end_of(best.1), ExcerptCut::Sentences)
    }

    /// Context at word boundaries around the quote, inside `within`, shared evenly between both
    /// sides; what one side cannot use goes to the other.
    fn words_around(&self, within: Range<usize>) -> Range<usize> {
        let q = self.quote.clone();
        let budget = EXCERPT_MAX_CHARS.saturating_sub(self.chars(q.clone()));
        let start = self.extend_left(within.start, budget / 2);
        let used_left = self.chars(start..q.start);
        let end = self.extend_right(within.end, budget - used_left);
        let used_right = self.chars(q.end..end);
        let start = self.extend_left(within.start, budget - used_right);
        start..end
    }

    /// The earliest word start at or after `floor` with at most `budget` characters before the
    /// quote; the quote's own start when none fits.
    fn extend_left(&self, floor: usize, budget: usize) -> usize {
        let n = self.n();
        let mut best = self.quote.start;
        for (count, (pos, c)) in n[floor..self.quote.start]
            .char_indices()
            .rev()
            .map(|(i, c)| (floor + i, c))
            .enumerate()
        {
            if count + 1 > budget {
                break;
            }
            if c != ' ' && (pos == floor || n[..pos].ends_with(' ')) && self.is_origin_start(pos) {
                best = pos;
            }
        }
        best
    }

    /// The latest word end at or before `ceiling` with at most `budget` characters after the
    /// quote; the quote's own end when none fits.
    fn extend_right(&self, ceiling: usize, budget: usize) -> usize {
        let n = self.n();
        let mut best = self.quote.end;
        for (count, (pos, c)) in n[self.quote.end..ceiling]
            .char_indices()
            .map(|(i, c)| (self.quote.end + i, c))
            .enumerate()
        {
            if count + 1 > budget {
                break;
            }
            let after = pos + c.len_utf8();
            if c != ' '
                && (after == ceiling || n[after..].starts_with(' '))
                && self.is_origin_end(after)
            {
                best = after;
            }
        }
        best
    }

    fn is_origin_start(&self, pos: usize) -> bool {
        let Some(c) = self.n()[pos..].chars().next() else {
            return false;
        };
        let Some(original) = self.text.original_range(pos..pos + c.len_utf8()) else {
            return false;
        };
        self.text
            .normalized_range_for_original(original)
            .is_some_and(|range| range.start == pos)
    }

    fn is_origin_end(&self, end: usize) -> bool {
        let Some((pos, c)) = self.n()[..end].char_indices().next_back() else {
            return false;
        };
        let Some(original) = self.text.original_range(pos..pos + c.len_utf8()) else {
            return false;
        };
        self.text
            .normalized_range_for_original(original)
            .is_some_and(|range| range.end == end)
    }

    fn excerpt(&self, range: Range<usize>, cut: ExcerptCut, lines: Option<LineSpan>) -> Excerpt {
        let span = |r: &Range<usize>| {
            NormalizedSpan::new(r.start as u64, r.end as u64)
                .expect("an excerpt holds a non-empty quote")
        };
        // The last character's origin can reach over the line break after a line-end hyphen;
        // that whitespace lies outside the normalized excerpt.
        let original = self
            .text
            .original_range(range.clone())
            .map_or("", |original| self.extracted[original].trim_end());
        Excerpt {
            text: self.n()[range.clone()].to_owned(),
            original: original.to_owned(),
            span: span(&range),
            quote: span(&self.quote),
            cut,
            lines,
        }
    }
}

fn edge_space_shares_origin(
    text: &NormalizedText,
    start: usize,
    end: usize,
    leading: bool,
) -> bool {
    let normalized = text.as_str();
    let (space, content) = if leading {
        let content_start = start + 1;
        let Some(c) = normalized[content_start..end].chars().next() else {
            return false;
        };
        (
            start..content_start,
            content_start..content_start + c.len_utf8(),
        )
    } else {
        let content_end = end - 1;
        let Some((offset, c)) = normalized[start..content_end].char_indices().next_back() else {
            return false;
        };
        (end - 1..end, start + offset..start + offset + c.len_utf8())
    };
    matches!(
        (text.original_range(space), text.original_range(content)),
        (Some(space), Some(content)) if space == content
    )
}

/// Character counts between chosen offsets of the normalized text, found in one pass.
struct CharCounter {
    offsets: Vec<usize>,
    counts: Vec<usize>,
}

impl CharCounter {
    fn new(n: &str, points: impl Iterator<Item = usize>) -> Self {
        let mut offsets: Vec<usize> = points.collect();
        offsets.sort_unstable();
        offsets.dedup();
        let mut counts = Vec::with_capacity(offsets.len());
        let (mut position, mut count) = (offsets.first().copied().unwrap_or(0), 0);
        for offset in &offsets {
            count += n[position..*offset].chars().count();
            position = *offset;
            counts.push(count);
        }
        Self { offsets, counts }
    }

    /// Characters from the first counted offset to `offset`, which must be a counted one.
    fn at(&self, offset: usize) -> usize {
        let index = self
            .offsets
            .binary_search(&offset)
            .expect("only counted offsets are asked for");
        self.counts[index]
    }
}

fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let slice = &text[range.clone()];
    let start = range.start + (slice.len() - slice.trim_start().len());
    let end = range.start + slice.trim_end().len();
    start..end.max(start)
}
