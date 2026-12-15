//! Mechanical check that a quote occurs in the archived text of a source version (FR-037).
//! Code alone sets the verification: nothing outside this module can build a [`VerifiedQuote`].

use std::ops::Range;

use super::normalize::{normalize, ExtractedText, HyphenMode, NormalizedText};
use crate::error::QuoteError;
use crate::ids::NormalizedSpan;
use crate::lang::primary_subtag;
use crate::ports::Timestamp;

#[cfg(test)]
#[path = "verify_tests.rs"]
mod verify_tests;

/// Changes whenever the normal form or the search changes, so a recorded verification says
/// which rules it was made under.
pub const VERIFIER_VERSION: &str = "quote-verify/1";

type HyphenDecision = (usize, bool);
type QuoteMatch = (usize, usize, Vec<HyphenDecision>);

/// A quote as proposed: its text and the language it claims to be in.
#[derive(Debug, Clone, Copy)]
pub struct QuoteSubmission<'a> {
    pub text: &'a str,
    pub language: &'a str,
}

/// When and where a verification happens (FR-093: a device never claims a verification that
/// was recorded elsewhere).
#[derive(Debug, Clone, Copy)]
pub struct VerificationContext<'a> {
    pub now: Timestamp,
    pub device: &'a str,
    pub verifier_version: &'a str,
}

impl<'a> VerificationContext<'a> {
    pub fn new(now: Timestamp, device: &'a str) -> Self {
        Self {
            now,
            device,
            verifier_version: VERIFIER_VERSION,
        }
    }
}

/// A quote found in the archived text of a source version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedQuote {
    exact_text: String,
    normalized_text: String,
    archived_span: Range<usize>,
    normalized_span: NormalizedSpan,
    hyphen_mode: HyphenMode,
    keep_hyphens: Vec<usize>,
    verified_at: Timestamp,
    verified_on_device: String,
    verifier_version: String,
}

impl VerifiedQuote {
    /// The passage as written in the archived text, not as proposed.
    pub fn exact_text(&self) -> &str {
        &self.exact_text
    }

    /// The canonical normalized quote slice from the full extracted text.
    pub fn normalized_text(&self) -> &str {
        &self.normalized_text
    }

    /// Byte range of the passage in the archived text of the source version.
    pub fn archived_span(&self) -> Range<usize> {
        self.archived_span.clone()
    }

    /// Span in the normalised text; quote ids are derived from it.
    pub fn normalized_span(&self) -> NormalizedSpan {
        self.normalized_span
    }

    pub fn hyphen_mode(&self) -> HyphenMode {
        self.hyphen_mode
    }

    /// Original byte offsets, relative to `exact_text`, of line-end hyphens read as compounds.
    pub fn keep_hyphens(&self) -> &[usize] {
        &self.keep_hyphens
    }

    pub fn verified_at(&self) -> Timestamp {
        self.verified_at
    }

    pub fn verified_on_device(&self) -> &str {
        &self.verified_on_device
    }

    pub fn verifier_version(&self) -> &str {
        &self.verifier_version
    }
}

/// Finds the quote in the extracted text, which is in `source_language`. The quote must be in
/// that language, non-empty, and occur after normalisation; the leftmost occurrence is reported.
/// Each line-end hyphen before a lowercase letter can independently be read as a word break or a
/// compound hyphen.
pub fn verify_quote(
    extracted: &ExtractedText,
    source_language: &str,
    quote: &QuoteSubmission<'_>,
    context: &VerificationContext<'_>,
) -> Result<VerifiedQuote, QuoteError> {
    let (expected, found) = (
        primary_subtag(source_language),
        primary_subtag(quote.language),
    );
    if expected != found {
        return Err(QuoteError::WrongLanguage { expected, found });
    }
    let archived_text = extracted.original();
    let haystack = extracted.normalized();
    let canonical = haystack;
    let mut candidates = Vec::new();
    for mode in [HyphenMode::Drop, HyphenMode::Keep] {
        let needle = normalize(quote.text, mode);
        let needle = needle.as_str().trim();
        if needle.is_empty() {
            return Err(QuoteError::Empty);
        }
        for (start, end, decisions) in flexible_matches(haystack, needle) {
            let Some(archived) = haystack.original_range(start..end) else {
                continue;
            };
            let Some(canonical_span) = canonical.normalized_range_for_original(archived.clone())
            else {
                continue;
            };
            let Ok(normalized_span) =
                NormalizedSpan::new(canonical_span.start as u64, canonical_span.end as u64)
            else {
                continue;
            };
            let keep_hyphens: Vec<usize> = decisions
                .into_iter()
                .filter_map(|(offset, keep)| {
                    if !keep {
                        return None;
                    }
                    let original = haystack.original_range(offset..offset + 1)?;
                    Some(original.start - archived.start)
                })
                .collect();
            candidates.push((
                archived.start,
                archived,
                normalized_span,
                mode,
                keep_hyphens,
            ));
        }
    }
    candidates.sort_by_key(|(start, _, _, mode, _)| (*start, *mode == HyphenMode::Keep));
    let Some((_, archived, normalized_span, _, keep_hyphens)) = candidates.into_iter().next()
    else {
        return Err(QuoteError::NotFound);
    };
    let optional_in_match = haystack
        .optional_hyphens()
        .iter()
        .filter_map(|offset| haystack.original_range(*offset..*offset + 1))
        .filter(|span| span.start >= archived.start && span.end <= archived.end)
        .count();
    let hyphen_mode = if keep_hyphens.len() == optional_in_match {
        HyphenMode::Keep
    } else {
        HyphenMode::Drop
    };
    Ok(VerifiedQuote {
        exact_text: archived_text[archived.clone()].to_owned(),
        normalized_text: canonical.as_str()
            [normalized_span.start() as usize..normalized_span.end() as usize]
            .to_owned(),
        archived_span: archived,
        normalized_span,
        hyphen_mode,
        keep_hyphens,
        verified_at: context.now,
        verified_on_device: context.device.to_owned(),
        verifier_version: context.verifier_version.to_owned(),
    })
}

/// Finds all occurrences while treating each optional line-end hyphen independently.
fn flexible_matches(haystack: &NormalizedText, needle: &str) -> Vec<QuoteMatch> {
    if haystack.optional_hyphens().is_empty() {
        return haystack
            .as_str()
            .match_indices(needle)
            .map(|(start, hit)| (start, start + hit.len(), Vec::new()))
            .collect();
    }
    let source: Vec<(usize, char)> = haystack.as_str().char_indices().collect();
    let query: Vec<char> = needle.chars().collect();
    let optional = haystack.optional_hyphens();
    let mut matches = Vec::new();
    for start in 0..source.len() {
        let source_offset = source[start].0;
        if optional.binary_search(&source_offset).is_ok() && query.first() != Some(&'-') {
            continue;
        }
        let mut decisions = Vec::new();
        if let Some((end, decisions)) =
            match_from(&source, optional, &query, start, 0, &mut decisions)
        {
            let end_offset = if end == source.len() {
                haystack.as_str().len()
            } else {
                source[end].0
            };
            matches.push((source_offset, end_offset, decisions));
        }
    }
    matches
}

fn match_from(
    source: &[(usize, char)],
    optional: &[usize],
    query: &[char],
    source_index: usize,
    query_index: usize,
    decisions: &mut Vec<HyphenDecision>,
) -> Option<(usize, Vec<HyphenDecision>)> {
    if query_index == query.len() {
        return Some((source_index, decisions.clone()));
    }
    let (offset, found) = *source.get(source_index)?;
    if optional.binary_search(&offset).is_ok() {
        decisions.push((offset, false));
        if let Some(result) = match_from(
            source,
            optional,
            query,
            source_index + 1,
            query_index,
            decisions,
        ) {
            return Some(result);
        }
        decisions.pop();
        if query[query_index] == '-' {
            decisions.push((offset, true));
            if let Some(result) = match_from(
                source,
                optional,
                query,
                source_index + 1,
                query_index + 1,
                decisions,
            ) {
                return Some(result);
            }
            decisions.pop();
        }
        return None;
    }
    (found == query[query_index]).then_some(())?;
    match_from(
        source,
        optional,
        query,
        source_index + 1,
        query_index + 1,
        decisions,
    )
}
