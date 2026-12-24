//! Normal form of a text for comparing a quote with its source (FR-037): Unicode NFKC (which
//! also resolves ligatures and no-break spaces), one space for every run of whitespace, and
//! line-end hyphenation joined. The result remembers where every character came from, so a span
//! found in the normalised text is reported in the archived text.

use std::ops::Range;

use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::UnicodeNormalization;

use crate::error::ValidationError;
use crate::ids::{BlobId, ExtractionFingerprint};

#[cfg(test)]
#[path = "normalize_tests.rs"]
mod normalize_tests;

/// Changes whenever the normal form changes, so that an extraction fingerprint says under which
/// rules its text hash and its quotes' offsets were made.
pub const NORMALIZER_VERSION: &str = "quote-normalize/2";

/// The fingerprint of an extracted text (FR-006): the sha256 of its normal form (the text that
/// quote spans and excerpt offsets refer to), the extractor's version and [`NORMALIZER_VERSION`].
pub fn extraction_fingerprint(
    extracted: &ExtractedText,
    extractor_version: &str,
) -> Result<ExtractionFingerprint, ValidationError> {
    ExtractionFingerprint::new(
        BlobId::of(extracted.normalized().as_str().as_bytes()),
        extractor_version,
        NORMALIZER_VERSION,
    )
}

/// An extracted text together with the normal form its quote spans and excerpt offsets refer
/// to. It is normalized once when made, so the fingerprint, the quote check and the excerpt of
/// one check share that work however large the source is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedText {
    original: String,
    normalized: NormalizedText,
}

impl ExtractedText {
    pub fn new(original: impl Into<String>) -> Self {
        let original = original.into();
        let normalized = normalize(&original, HyphenMode::Keep);
        Self {
            original,
            normalized,
        }
    }

    /// The text as extracted, with its paragraph and line breaks.
    pub fn original(&self) -> &str {
        &self.original
    }

    /// Its normal form under [`HyphenMode::Keep`].
    pub fn normalized(&self) -> &NormalizedText {
        &self.normalized
    }
}

/// How a hyphen at the end of a line followed by a lowercase letter is read. A line-end hyphen
/// before a capital letter is always a compound hyphen and stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HyphenMode {
    /// The hyphen only breaks the word (`Ge-` / `schwindigkeit`) and is removed.
    Drop,
    /// The hyphen belongs to a compound (`closed-` / `form`) and stays.
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Origin {
    /// Byte offset of the character in the normalised text.
    start: usize,
    /// Byte range of what it came from in the original.
    from: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedText {
    text: String,
    origins: Vec<Origin>,
    optional_hyphens: Vec<usize>,
}

impl NormalizedText {
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The original byte range that produced the normalised byte range, from the start of the
    /// first character to the end of the last one. `None` for an empty range or one that does
    /// not lie on character boundaries of the text.
    pub fn original_range(&self, normalized: Range<usize>) -> Option<Range<usize>> {
        if normalized.start >= normalized.end || normalized.end > self.text.len() {
            return None;
        }
        let first = self
            .origins
            .binary_search_by_key(&normalized.start, |o| o.start)
            .ok()?;
        let last = match self
            .origins
            .binary_search_by_key(&normalized.end, |o| o.start)
        {
            Ok(index) => index.checked_sub(1)?,
            Err(index) if normalized.end == self.text.len() => index.checked_sub(1)?,
            Err(_) => return None,
        };
        (first <= last).then(|| self.origins[first].from.start..self.origins[last].from.end)
    }

    /// The normalised byte range whose output characters came from this original range.
    pub fn normalized_range_for_original(&self, original: Range<usize>) -> Option<Range<usize>> {
        if original.start >= original.end {
            return None;
        }
        // Origins follow the original text forwards: both ends of their source ranges never
        // decrease, so the first and the last origin that overlap are found by binary search.
        let first = self
            .origins
            .partition_point(|o| o.from.end <= original.start);
        let last = self
            .origins
            .partition_point(|o| o.from.start < original.end)
            .checked_sub(1)?;
        if first > last {
            return None;
        }
        Some(
            self.origins[first].start
                ..self.origins[last].start
                    + self.text[self.origins[last].start..]
                        .chars()
                        .next()?
                        .len_utf8(),
        )
    }

    /// Byte offsets of line-end hyphens that may be kept as compounds or dropped as line breaks.
    pub fn optional_hyphens(&self) -> &[usize] {
        &self.optional_hyphens
    }

    fn push(&mut self, c: char, from: Range<usize>) {
        if c.is_whitespace() {
            if let (true, Some(last)) = (self.text.ends_with(' '), self.origins.last_mut()) {
                last.from.end = last.from.end.max(from.end);
                return;
            }
            self.origins.push(Origin {
                start: self.text.len(),
                from,
            });
            self.text.push(' ');
            return;
        }
        self.origins.push(Origin {
            start: self.text.len(),
            from,
        });
        self.text.push(c);
    }
}

/// Characters that mark a possible line break inside a word and show nothing: soft hyphen,
/// zero-width space, word joiner and byte order mark.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}' | '\u{2060}' | '\u{feff}')
}

fn is_hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{2011}')
}

pub fn normalize(original: &str, mode: HyphenMode) -> NormalizedText {
    normalize_with(original, mode, false, &[])
}

/// The text a validator reads: the same normal form as [`normalize`] (hyphenation joined),
/// except that superscripts, subscripts and fractions stay what they are, because `m/s\u{b2}`
/// must not become `m/s2`, nor `2\u{bd}` start with 21.
pub fn normalize_for_reading(original: &str) -> NormalizedText {
    normalize_for_reading_with_mode(original, HyphenMode::Drop)
}

pub fn normalize_for_reading_with_mode(original: &str, mode: HyphenMode) -> NormalizedText {
    normalize_with(original, mode, true, &[])
}

/// Normalizes text while preserving only the line-end hyphens at the supplied original offsets.
pub fn normalize_for_reading_with_choices(
    original: &str,
    keep_hyphens: &[usize],
) -> NormalizedText {
    normalize_with(original, HyphenMode::Drop, true, keep_hyphens)
}

pub(super) fn is_script(c: char) -> bool {
    matches!(c, '\u{b2}' | '\u{b3}' | '\u{b9}' | '\u{2070}'..='\u{209f}')
}

/// Fractions of one character, such as `\u{bd}`.
pub(crate) fn is_fraction(c: char) -> bool {
    matches!(c, '\u{bc}'..='\u{be}' | '\u{2150}'..='\u{215f}' | '\u{2189}')
}

fn normalize_with(
    original: &str,
    mode: HyphenMode,
    keep_scripts: bool,
    keep_hyphens: &[usize],
) -> NormalizedText {
    let chars: Vec<(usize, char)> = original.char_indices().collect();
    let end_of = |i: usize| chars.get(i).map_or(original.len(), |(offset, _)| *offset);
    let mut out = NormalizedText {
        text: String::with_capacity(original.len()),
        origins: Vec::with_capacity(original.len()),
        optional_hyphens: Vec::new(),
    };
    let mut i = 0;
    while i < chars.len() {
        let (offset, c) = chars[i];
        if is_invisible(c) {
            // A soft hyphen shown at the end of a line breaks a word that has no hyphen.
            i = broken_by_soft_hyphen(&chars, i).unwrap_or(i + 1);
            continue;
        }
        if is_hyphen(c) {
            if let Some(next) = line_end_hyphen(&chars, i) {
                let after = chars[next].1;
                let before = out.text.chars().next_back();
                if before.is_some_and(char::is_numeric) && after.is_alphabetic() {
                    // No word is broken after a digit: `2-` / `methyl` is a compound.
                    out.push('-', offset..end_of(next));
                    i = next;
                    continue;
                }
                if before.is_some_and(char::is_alphabetic) && after.is_alphanumeric() {
                    let optional = after.is_lowercase();
                    let keep = if optional {
                        keep_hyphens.contains(&offset) || mode == HyphenMode::Keep
                    } else {
                        true
                    };
                    if !keep {
                        i = next;
                        continue;
                    }
                    if optional {
                        out.optional_hyphens.push(out.text.len());
                    }
                    out.push('-', offset..end_of(next));
                    i = next;
                    continue;
                }
            }
        }
        if c.is_whitespace() {
            let mut j = i;
            while chars.get(j).is_some_and(|(_, w)| w.is_whitespace()) {
                j += 1;
            }
            out.push(' ', offset..end_of(j));
            i = j;
            continue;
        }
        let mut j = i + 1;
        while let Some((_, next)) = chars.get(j) {
            if broken_by_soft_hyphen(&chars, j).is_some() {
                break;
            }
            if is_invisible(*next) || canonical_combining_class(*next) != 0 {
                j += 1;
            } else {
                break;
            }
        }
        if keep_scripts && (is_script(c) || is_fraction(c)) {
            out.push(c, offset..end_of(j));
            i = j;
            continue;
        }
        let cluster: String = original[offset..end_of(j)]
            .chars()
            .filter(|c| !is_invisible(*c))
            .collect();
        for folded in cluster.nfkc() {
            let folded = if is_hyphen(folded) { '-' } else { folded };
            out.push(folded, offset..end_of(j));
        }
        i = j;
    }
    out
}

/// Where the word goes on when `chars[i]` is a soft hyphen that ends a line.
fn broken_by_soft_hyphen(chars: &[(usize, char)], i: usize) -> Option<usize> {
    (chars[i].1 == '\u{ad}')
        .then(|| line_end_hyphen(chars, i))
        .flatten()
}

/// When the hyphen at `chars[i]` ends a line (optional blanks, a line break, optional
/// whitespace), the index of the first character of the next line.
fn line_end_hyphen(chars: &[(usize, char)], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while chars.get(j).is_some_and(|(_, c)| matches!(c, ' ' | '\t')) {
        j += 1;
    }
    let mut breaks = 0;
    while let Some((_, c)) = chars.get(j) {
        match c {
            '\n' => breaks += 1,
            '\r' | ' ' | '\t' => {}
            _ => break,
        }
        j += 1;
    }
    (breaks == 1 && j < chars.len()).then_some(j)
}
