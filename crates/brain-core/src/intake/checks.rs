//! The checks of intake, in the order they run: source, quote, type validation, duplicate,
//! frame. Each returns what it found or the first reason to reject.

use std::collections::BTreeSet;

use super::types::{Content, Context, Draft, SourceMaterial, SourceOrigin};
use super::{AcceptedQuote, CheckName, Disposition, Reason, Rejection};
use crate::actor::Actor;
use crate::claim::{duplicate_key, free_text_key, Claim, ClaimKind, FactRelease, StructuredValue};
use crate::conflict::{detect, ComparedClaim, Finding, Rules};
use crate::error::{ClaimKindError, IntakeError};
use crate::ids::{ClaimId, PageId, QuoteId};
use crate::quote::{
    verify_quote, ExtractedText, QuoteSubmission, VerificationContext, VerifiedQuote,
};
use crate::validate::{validate_with_hyphen_choices, ValidationFailure, ValidationFlag};

fn reject(check: CheckName, error: IntakeError) -> Rejection {
    Rejection {
        check,
        reason: Reason::Intake(error),
    }
}

/// The source check: the claim names a quote, every quote names a known source version, no
/// source is the assistant's own output, and derivation is stated consistently (FR-005, FR-047).
pub(super) fn source<'a>(
    ctx: &Context<'a>,
    draft: &Draft,
) -> Result<Vec<&'a SourceMaterial<'a>>, Rejection> {
    let fail = |error| Err(reject(CheckName::Source, error));
    if draft.quotes.is_empty() {
        return fail(IntakeError::MissingQuote);
    }
    match (draft.derived, draft.derived_from.is_empty()) {
        (true, true) => return fail(IntakeError::DerivationMissing),
        (false, false) => return fail(IntakeError::DerivationNotMarked),
        _ => {}
    }
    let mut found = Vec::new();
    for quote in &draft.quotes {
        let Some(source) = ctx
            .sources
            .iter()
            .find(|s| s.version == quote.source_version && s.extraction == quote.source_extraction)
        else {
            return fail(IntakeError::UnknownSourceVersion);
        };
        if source.origin == SourceOrigin::AssistantOutput {
            return fail(IntakeError::AssistantOutputAsSource);
        }
        found.push(source);
    }
    Ok(found)
}

/// The quote check: every quote occurs in the archived text of its source version (FR-037).
pub(super) fn quotes(
    ctx: &Context<'_>,
    draft: &Draft,
    sources: &[&SourceMaterial<'_>],
) -> Result<Vec<VerifiedQuote>, Rejection> {
    let context = VerificationContext::new(ctx.now, ctx.device);
    draft
        .quotes
        .iter()
        .zip(sources)
        .enumerate()
        .map(|(index, (quote, source))| {
            let submission = QuoteSubmission {
                text: &quote.text,
                language: &quote.language,
            };
            let text = ExtractedText::new(source.text);
            verify_quote(&text, source.language, &submission, &context).map_err(|error| Rejection {
                check: CheckName::Quote,
                reason: Reason::Quote { index, error },
            })
        })
        .collect()
}

/// How the type validation ended.
pub(super) enum Validation {
    Passed {
        kind: ClaimKind,
        flags: Vec<ValidationFlag>,
        supporting: Vec<usize>,
    },
    /// Not applicable (free text) or failed and released by the user.
    Unchecked {
        release: FactRelease,
        failed: Vec<Vec<ValidationFailure>>,
    },
}

pub(super) fn kind_rejection(error: ClaimKindError) -> Rejection {
    reject(CheckName::TypeValidation, IntakeError::ClaimKind(error))
}

/// A release is the user's alone and never makes an assessment or an opinion a fact.
fn release_allowed(draft: &Draft) -> Result<(), Rejection> {
    if draft.release != FactRelease::UserReleased {
        return Ok(());
    }
    if draft.actor != Actor::User {
        return Err(reject(
            CheckName::TypeValidation,
            IntakeError::ReleaseNotPermitted,
        ));
    }
    ClaimKind::determine(draft.content.class(), draft.ty, draft.release)
        .map(|_| ())
        .map_err(kind_rejection)
}

/// The type validation: a structured claim must be supported by at least one of its quotes,
/// as its type's validator decides (FR-039). Free text has nothing to check mechanically.
pub(super) fn type_validation(
    ctx: &Context<'_>,
    draft: &Draft,
    verified: &[VerifiedQuote],
) -> Result<Validation, Rejection> {
    release_allowed(draft)?;
    match &draft.content {
        Content::FreeText(text) => {
            if text.trim().is_empty() {
                return Err(reject(CheckName::TypeValidation, IntakeError::EmptyContent));
            }
            Ok(Validation::Unchecked {
                release: draft.release,
                failed: Vec::new(),
            })
        }
        Content::Structured(value) => validate_structured(ctx, draft, value, verified),
    }
}

fn validate_structured(
    ctx: &Context<'_>,
    draft: &Draft,
    value: &StructuredValue,
    verified: &[VerifiedQuote],
) -> Result<Validation, Rejection> {
    let mut kind = None;
    let mut flags: Vec<ValidationFlag> = Vec::new();
    let mut supporting = Vec::new();
    let mut failed = Vec::new();
    for (index, (quote, text)) in draft.quotes.iter().zip(verified).enumerate() {
        match validate_with_hyphen_choices(
            ctx.vocabulary,
            draft.ty,
            value,
            text.exact_text(),
            &quote.language,
            text.keep_hyphens(),
        ) {
            Ok(validated) => {
                kind.get_or_insert(validated.kind);
                for flag in validated.flags {
                    if !flags.contains(&flag) {
                        flags.push(flag);
                    }
                }
                supporting.push(index);
                failed.push(Vec::new());
            }
            Err(failures) => failed.push(failures),
        }
    }
    if let Some(kind) = kind {
        return Ok(Validation::Passed {
            kind,
            flags,
            supporting,
        });
    }
    if draft.release == FactRelease::UserReleased {
        return Ok(Validation::Unchecked {
            release: FactRelease::UserReleased,
            failed,
        });
    }
    Err(Rejection {
        check: CheckName::TypeValidation,
        reason: Reason::Validation { failures: failed },
    })
}

fn same_frames(draft: &Draft, independent: bool, frames: &BTreeSet<PageId>) -> bool {
    draft.frame_independent == independent
        && draft
            .frames
            .iter()
            .map(|f| f.frame)
            .collect::<BTreeSet<_>>()
            == *frames
}

/// The duplicate check: an existing claim with the same content under the same frames (FR-004).
/// The smallest id decides when several match.
pub(super) fn duplicate(ctx: &Context<'_>, draft: &Draft) -> Option<ClaimId> {
    let key = match &draft.content {
        Content::Structured(value) => duplicate_key(ctx.vocabulary.units(), draft.ty, value),
        Content::FreeText(text) => free_text_key(draft.ty, text, draft.free_text_position()),
    };
    ctx.existing
        .iter()
        .filter(|e| e.key == key && same_frames(draft, e.frame_independent, &e.frames))
        .map(|e| e.id)
        .min()
}

/// The frame check: at least one frame, or an explicit declaration that there is none (FR-068).
pub(super) fn frame(draft: &Draft) -> Result<(), Rejection> {
    match (draft.frame_independent, draft.frames.is_empty()) {
        (true, true) | (false, false) => Ok(()),
        (false, true) => Err(reject(CheckName::Frame, IntakeError::MissingFrame)),
        (true, false) => Err(reject(
            CheckName::Frame,
            IntakeError::ConflictingFrameDeclaration,
        )),
    }
}

pub(super) fn new_claim(
    draft: &Draft,
    kind: ClaimKind,
    release: FactRelease,
) -> Result<Disposition, Rejection> {
    let class = draft.content.class();
    let mut claim = Claim::new(
        draft.claim_id,
        draft.page_id,
        class,
        draft.ty,
        kind,
        release,
    )
    .map_err(kind_rejection)?;
    claim.frame_independent = draft.frame_independent;
    claim.derived = draft.derived;
    Ok(Disposition::NewClaim(Box::new(claim)))
}

/// What the new claim contradicts, or differs from only by frame, time or scope. `None` for free
/// text about which a model suggested nothing: code cannot compare it.
pub(super) fn contradictions(
    ctx: &Context<'_>,
    draft: &Draft,
    claim: &Claim,
) -> Option<Vec<Finding>> {
    let value = match &draft.content {
        Content::Structured(value) => Some(value.clone()),
        Content::FreeText(_) if ctx.candidates.is_empty() => return None,
        Content::FreeText(_) => None,
    };
    let new = ComparedClaim {
        id: claim.id,
        ty: claim.ty,
        kind: claim.kind,
        value,
        frames: draft.frames.iter().map(|link| link.frame).collect(),
        valid_from: claim.valid_from,
        valid_to: claim.valid_to,
    };
    let rules = Rules {
        units: ctx.vocabulary.units(),
        confirmed_frames: ctx.confirmed_frames,
    };
    Some(detect(&rules, &new, ctx.compared, ctx.candidates, ctx.now))
}

pub(super) fn accept(
    draft: &Draft,
    verified: Vec<VerifiedQuote>,
    keep: Option<&[usize]>,
) -> Vec<AcceptedQuote> {
    verified
        .into_iter()
        .enumerate()
        .filter(|(index, _)| keep.is_none_or(|k| k.contains(index)))
        .map(|(index, quote)| {
            let source_version = draft.quotes[index].source_version;
            let source_extraction = draft.quotes[index].source_extraction;
            AcceptedQuote {
                id: QuoteId::derive_in_extraction(&source_extraction, &quote.normalized_span()),
                source_version,
                source_extraction,
                language: draft.quotes[index].language.clone(),
                verified: quote,
            }
        })
        .collect()
}
