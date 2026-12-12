//! Normal form of a text for comparing a quote with its source (FR-037): Unicode NFKC (which
//! also resolves ligatures and no-break spaces), one space for every run of whitespace, and
//! line-end hyphenation joined. The result remembers where every character came from, so a span
//! found in the normalised text is reported in the archived text.

use std::ops::Range;

use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::UnicodeNormalization;

#[cfg(test)]
#[path = "normalize_tests.rs"]
mod normalize_tests;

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
    let chars: Vec<(usize, char)> = original.char_indices().collect();
    let end_of = |i: usize| chars.get(i).map_or(original.len(), |(offset, _)| *offset);
    let mut out = NormalizedText {
        text: String::with_capacity(original.len()),
        origins: Vec::with_capacity(original.len()),
    };
    let mut i = 0;
    while i < chars.len() {
        let (offset, c) = chars[i];
        if is_invisible(c) {
            i += 1;
            continue;
        }
        if is_hyphen(c) {
            if let Some(next) = line_end_hyphen(&chars, i) {
                let after = chars[next].1;
                let after_letter = out
                    .text
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphabetic);
                if after_letter && after.is_alphanumeric() {
                    if after.is_lowercase() && mode == HyphenMode::Drop {
                        i = next;
                        continue;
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
        while chars
            .get(j)
            .is_some_and(|(_, m)| canonical_combining_class(*m) != 0 && !is_invisible(*m))
        {
            j += 1;
        }
        let cluster = &original[offset..end_of(j)];
        for folded in cluster.nfkc() {
            let folded = if is_hyphen(folded) { '-' } else { folded };
            out.push(folded, offset..end_of(j));
        }
        i = j;
    }
    out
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
