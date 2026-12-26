//! Type validation of structured claims (FR-039, FR-040): a deterministic validator per claim
//! type decides whether subject, property, value, scope and qualifier are supported by the
//! quote and bound to each other, and whether negation and hedging in the quote are reflected
//! in the claim. A model never takes part; every refusal is a typed [`ValidationFailure`].

mod assessment;
mod definition;
mod event;
mod expr;
mod failure;
mod formula;
mod measured;
mod modality;
mod opinion;
mod position;
mod procedure;
mod quantity;
mod rendering;
mod software;
mod support;
mod view;

use crate::claim::{ClaimKind, ClaimType, StructuredValue};
use crate::lang::Vocabulary;
use crate::quote::HyphenMode;

pub(crate) use expr::canonical as canonical_expression;
pub use failure::{Part, Validated, ValidationFailure, ValidationFlag};
pub use rendering::check_rendering;
pub use support::Anchors;
pub use view::QuoteView;

#[cfg(test)]
mod fixture_claims_tests;
#[cfg(test)]
#[path = "mod_tests.rs"]
mod mod_tests;
#[cfg(test)]
mod test_helpers_tests;

/// What a validator found: where the claim lies in the quote, for the negation and hedge
/// checks, and what the user should see.
pub struct Checked {
    pub anchors: Vec<Anchors>,
    pub flags: Vec<ValidationFlag>,
}

/// The deterministic check of one claim type.
pub trait Validator {
    fn claim_type(&self) -> ClaimType;

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>>;
}

pub fn validator_for(ty: ClaimType) -> &'static dyn Validator {
    match ty {
        ClaimType::Definition => &definition::Definition,
        ClaimType::Formula => &formula::Formula,
        ClaimType::MeasuredValue => &measured::MeasuredValue,
        ClaimType::Event => &event::Event,
        ClaimType::SoftwareBehaviour => &software::SoftwareBehaviour,
        ClaimType::Procedure => &procedure::Procedure,
        ClaimType::Assessment => &assessment::Assessment,
        ClaimType::Opinion => &opinion::Opinion,
    }
}

/// Validates `claim` against `quote`, which is in `language`. A claim that passes is a fact when
/// its type is verifiable and a position when it is an assessment or an opinion. Failures are
/// collected, so one call shows everything that is wrong.
pub fn validate(
    vocabulary: &Vocabulary,
    ty: ClaimType,
    claim: &StructuredValue,
    quote: &str,
    language: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    validate_with_hyphen_mode(vocabulary, ty, claim, quote, language, HyphenMode::Drop)
}

/// Validates a verified quote using the line-end hyphen reading that matched its archive.
pub fn validate_with_hyphen_mode(
    vocabulary: &Vocabulary,
    ty: ClaimType,
    claim: &StructuredValue,
    quote: &str,
    language: &str,
    hyphen_mode: HyphenMode,
) -> Result<Validated, Vec<ValidationFailure>> {
    let view = QuoteView::new_with_hyphen_mode(vocabulary, language, quote, hyphen_mode)
        .map_err(|f| vec![f])?;
    validate_view(ty, claim, view)
}

/// Validates a verified quote using the per-hyphen interpretation that matched its archive.
pub fn validate_with_hyphen_choices(
    vocabulary: &Vocabulary,
    ty: ClaimType,
    claim: &StructuredValue,
    quote: &str,
    language: &str,
    keep_hyphens: &[usize],
) -> Result<Validated, Vec<ValidationFailure>> {
    let view = QuoteView::new_with_hyphen_choices(vocabulary, language, quote, keep_hyphens, None)
        .map_err(|f| vec![f])?;
    validate_view(ty, claim, view)
}

fn validate_view(
    ty: ClaimType,
    claim: &StructuredValue,
    view: QuoteView<'_>,
) -> Result<Validated, Vec<ValidationFailure>> {
    let checked = validator_for(ty).check(&view, claim)?;
    let mut failures = Vec::new();
    let mut flags = checked.flags;
    for anchors in &checked.anchors {
        let (found, more) = modality::check(&view, claim, anchors);
        for failure in found {
            if !failures.contains(&failure) {
                failures.push(failure);
            }
        }
        for flag in more {
            if !flags.contains(&flag) {
                flags.push(flag);
            }
        }
    }
    if !failures.is_empty() {
        return Err(failures);
    }
    let kind = if ty.is_position_type() {
        ClaimKind::Position
    } else {
        ClaimKind::Fact
    };
    Ok(Validated { kind, flags })
}
