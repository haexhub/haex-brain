//! Quotes: the normal form that makes a quote comparable with its source, and the check that a
//! quote occurs in the archived text of a source version (FR-037).

mod normalize;
mod verify;

pub use normalize::{
    normalize, normalize_for_reading, normalize_for_reading_with_choices,
    normalize_for_reading_with_mode, HyphenMode, NormalizedText,
};
pub use verify::{
    verify_quote, QuoteSubmission, VerificationContext, VerifiedQuote, VERIFIER_VERSION,
};
