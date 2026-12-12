//! Mechanical check that a quote occurs in the archived text of a source version (FR-037).
//! Code alone sets the verification: nothing outside this module can build a [`VerifiedQuote`].

use std::ops::Range;

use super::normalize::{normalize, HyphenMode};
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
    archived_span: Range<usize>,
    normalized_span: NormalizedSpan,
    hyphen_mode: HyphenMode,
    verified_at: Timestamp,
    verified_on_device: String,
    verifier_version: String,
}

impl VerifiedQuote {
    /// The passage as written in the archived text, not as proposed.
    pub fn exact_text(&self) -> &str {
        &self.exact_text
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

/// Finds the quote in `archived_text`, which is in `source_language`. The quote must be in that
/// language, non-empty, and occur after normalisation; the leftmost occurrence is reported. A
/// line-end hyphen before a lowercase letter is first read as a break in the word and then as a
/// compound hyphen.
pub fn verify_quote(
    archived_text: &str,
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
    let mut candidates = Vec::new();
    for mode in [HyphenMode::Drop, HyphenMode::Keep] {
        let needle = normalize(quote.text, mode);
        let needle = needle.as_str().trim();
        if needle.is_empty() {
            return Err(QuoteError::Empty);
        }
        let haystack = normalize(archived_text, mode);
        for start in haystack
            .as_str()
            .match_indices(needle)
            .map(|(start, _)| start)
        {
            let end = start + needle.len();
            let Some(archived) = haystack.original_range(start..end) else {
                continue;
            };
            let canonical = normalize(archived_text, HyphenMode::Keep);
            let Some(canonical_span) = canonical.normalized_range_for_original(archived.clone())
            else {
                continue;
            };
            let Ok(normalized_span) =
                NormalizedSpan::new(canonical_span.start as u64, canonical_span.end as u64)
            else {
                continue;
            };
            candidates.push((archived.start, archived, normalized_span, mode));
        }
    }
    candidates.sort_by_key(|(start, _, _, mode)| (*start, *mode == HyphenMode::Keep));
    let Some((_, archived, normalized_span, hyphen_mode)) = candidates.into_iter().next() else {
        return Err(QuoteError::NotFound);
    };
    Ok(VerifiedQuote {
        exact_text: archived_text[archived.clone()].to_owned(),
        archived_span: archived,
        normalized_span,
        hyphen_mode,
        verified_at: context.now,
        verified_on_device: context.device.to_owned(),
        verifier_version: context.verifier_version.to_owned(),
    })
}
