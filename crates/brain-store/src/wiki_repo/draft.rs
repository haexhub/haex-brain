//! The JSON form in which a proposal keeps its draft, and reading it back.

use brain_core::actor::Actor;
use brain_core::claim::{ClaimType, FactRelease, Position, StructuredValue};
use brain_core::ids::{ClaimId, PageId, SourceExtractionId, SourceVersionId};
use brain_core::intake::{Content, Draft, FrameBasis, FrameLink, QuoteDraft};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::codec::{from_json, to_json};
use crate::error::{StoreError, StoreResult};

/// What a proposal keeps once content it repeats was permanently removed (FR-061).
const REMOVED: &str = "{}";

#[derive(Serialize, Deserialize)]
struct DraftJson {
    claim_id: ClaimId,
    page_id: PageId,
    #[serde(rename = "type")]
    ty: ClaimType,
    content: ContentJson,
    position: Option<Position>,
    quotes: Vec<QuoteJson>,
    frame_independent: bool,
    frames: Vec<FrameJson>,
    derived: bool,
    derived_from: Vec<ClaimId>,
    release: FactRelease,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read_from: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
enum ContentJson {
    Structured(StructuredValue),
    FreeText(String),
}

#[derive(Serialize, Deserialize)]
struct QuoteJson {
    source_version: SourceVersionId,
    source_extraction: SourceExtractionId,
    text: String,
    language: String,
}

#[derive(Serialize, Deserialize)]
struct FrameJson {
    frame: PageId,
    basis: String,
}

pub(super) fn basis_text(basis: FrameBasis) -> &'static str {
    match basis {
        FrameBasis::StatedBySource => "stated_by_source",
        FrameBasis::Inferred => "inferred",
    }
}

pub(super) fn basis_from(text: &str) -> StoreResult<FrameBasis> {
    [FrameBasis::StatedBySource, FrameBasis::Inferred]
        .into_iter()
        .find(|basis| basis_text(*basis) == text)
        .ok_or_else(|| StoreError::Corrupt {
            field: "frame basis",
            reason: format!("{text:?} is no frame basis"),
        })
}

/// `read_from` is the free text a model read the content from.
pub(super) fn draft_json(draft: &Draft, read_from: Option<&str>) -> String {
    // As a `Value`, so that the keys keep the order of the rows that exist already.
    to_json(&json!(DraftJson {
        claim_id: draft.claim_id,
        page_id: draft.page_id,
        ty: draft.ty,
        content: match &draft.content {
            Content::Structured(value) => ContentJson::Structured(value.clone()),
            Content::FreeText(text) => ContentJson::FreeText(text.clone()),
        },
        position: draft.position.clone(),
        quotes: draft
            .quotes
            .iter()
            .map(|quote| QuoteJson {
                source_version: quote.source_version,
                source_extraction: quote.source_extraction,
                text: quote.text.clone(),
                language: quote.language.clone(),
            })
            .collect(),
        frame_independent: draft.frame_independent,
        frames: draft
            .frames
            .iter()
            .map(|link| FrameJson {
                frame: link.frame,
                basis: basis_text(link.basis).to_owned(),
            })
            .collect(),
        derived: draft.derived,
        derived_from: draft.derived_from.clone(),
        release: draft.release,
        read_from: read_from.map(str::to_owned),
    }))
}

/// The draft `actor` proposed and the free text a model read its content from; `None` when it was
/// permanently removed.
pub(super) fn draft_from(json: &str, actor: Actor) -> StoreResult<Option<(Draft, Option<String>)>> {
    if json == REMOVED {
        return Ok(None);
    }
    let draft: DraftJson = from_json("claim draft", json)?;
    let frames = draft
        .frames
        .into_iter()
        .map(|link| {
            Ok(FrameLink {
                frame: link.frame,
                basis: basis_from(&link.basis)?,
            })
        })
        .collect::<StoreResult<_>>()?;
    let read = Draft {
        claim_id: draft.claim_id,
        page_id: draft.page_id,
        actor,
        ty: draft.ty,
        content: match draft.content {
            ContentJson::Structured(value) => Content::Structured(value),
            ContentJson::FreeText(text) => Content::FreeText(text),
        },
        position: draft.position,
        quotes: draft
            .quotes
            .into_iter()
            .map(|quote| QuoteDraft {
                source_version: quote.source_version,
                source_extraction: quote.source_extraction,
                text: quote.text,
                language: quote.language,
            })
            .collect(),
        frame_independent: draft.frame_independent,
        frames,
        derived: draft.derived,
        derived_from: draft.derived_from,
        release: draft.release,
    };
    Ok(Some((read, draft.read_from)))
}
