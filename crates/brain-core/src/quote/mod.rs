//! Quotes: the normal form that makes a quote comparable with its source, the check that a
//! quote occurs in the archived text of a source version (FR-037), and the evidence excerpt
//! around it (FR-094).

mod excerpt;
mod normalize;
mod verify;

pub use excerpt::{
    evidence_excerpt, repository_excerpt, Excerpt, ExcerptCut, LineSpan, EXCERPT_MAX_CHARS,
};
pub(crate) use normalize::is_fraction;
pub use normalize::{
    extraction_fingerprint, normalize, normalize_for_reading, normalize_for_reading_with_choices,
    normalize_for_reading_with_mode, ExtractedText, HyphenMode, NormalizedText, NORMALIZER_VERSION,
};
pub use verify::{
    verify_quote, QuoteSubmission, VerificationContext, VerifiedQuote, VERIFIER_VERSION,
};
