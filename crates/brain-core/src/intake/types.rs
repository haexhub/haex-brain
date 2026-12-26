//! What goes into intake: the draft of a claim and the facts the checks need from the host.

use std::collections::BTreeSet;

use crate::actor::Actor;
use crate::claim::{ClaimClass, ClaimType, FactRelease, Position, StructuredValue};
use crate::conflict::{Candidate, ComparedClaim};
use crate::ids::{ClaimId, PageId, SourceExtractionId, SourceVersionId};
use crate::lang::Vocabulary;
use crate::ports::Timestamp;

/// A claim as proposed: structured, or prose that nobody has structured yet. A draft holds one
/// of these, so the size difference of the variants costs nothing worth a box in every caller.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum Content {
    Structured(StructuredValue),
    FreeText(String),
}

impl Content {
    pub fn class(&self) -> ClaimClass {
        match self {
            Content::Structured(_) => ClaimClass::Structured,
            Content::FreeText(_) => ClaimClass::FreeText,
        }
    }
}

/// A quote as proposed, with the source version it is said to come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteDraft {
    pub source_version: SourceVersionId,
    /// The extraction the quote is taken from; one source version can have several (for
    /// example the files of a repository commit).
    pub source_extraction: SourceExtractionId,
    pub text: String,
    pub language: String,
}

/// Whether a frame is named by the source or was worked out (FR-068); inferred ones are shown
/// as such.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameBasis {
    StatedBySource,
    Inferred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLink {
    pub frame: PageId,
    pub basis: FrameBasis,
}

/// A proposal as it arrives, from any actor. The ids are chosen by the caller so that intake
/// stays free of randomness.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub claim_id: ClaimId,
    pub page_id: PageId,
    pub actor: Actor,
    pub ty: ClaimType,
    pub content: Content,
    /// Attribution for free-text positions; structured positions carry this on their value.
    pub position: Option<Position>,
    pub quotes: Vec<QuoteDraft>,
    pub frame_independent: bool,
    pub frames: Vec<FrameLink>,
    pub derived: bool,
    pub derived_from: Vec<ClaimId>,
    /// Honoured only for the user (FR-058).
    pub release: FactRelease,
}

impl Draft {
    /// Who holds a free-text claim. `None` for a structured claim, whose value names its holder,
    /// and for a blank holder, which names nobody.
    pub fn free_text_position(&self) -> Option<&Position> {
        match self.content {
            Content::Structured(_) => None,
            Content::FreeText(_) => self
                .position
                .as_ref()
                .filter(|position| !position.holder.trim().is_empty()),
        }
    }
}

/// Where the text of a source version came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceOrigin {
    External,
    /// Written by the assistant itself; never a source (FR-047).
    AssistantOutput,
}

/// An archived source version, as the host read it back.
#[derive(Debug, Clone, Copy)]
pub struct SourceMaterial<'a> {
    pub version: SourceVersionId,
    pub extraction: SourceExtractionId,
    pub text: &'a str,
    pub language: &'a str,
    pub origin: SourceOrigin,
}

/// A live claim of the wiki, reduced to what the duplicate check compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingClaim {
    pub id: ClaimId,
    /// From `claim::duplicate_key` or `claim::free_text_key`.
    pub key: String,
    pub frame_independent: bool,
    pub frames: BTreeSet<PageId>,
}

/// Everything intake reads besides the draft.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub vocabulary: &'a Vocabulary,
    pub sources: &'a [SourceMaterial<'a>],
    pub existing: &'a [ExistingClaim],
    /// The live claims of the wiki that can contradict another.
    pub compared: &'a [ComparedClaim],
    /// The conflicts of this claim with `compared` ones that a model suggested; empty without one.
    pub candidates: &'a [Candidate],
    /// See [`crate::conflict::Rules::confirmed_frames`].
    pub confirmed_frames: &'a BTreeSet<PageId>,
    pub now: Timestamp,
    pub device: &'a str,
}
