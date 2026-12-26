//! Shared builders for the intake tests.

use std::sync::OnceLock;

use uuid::Uuid;

use crate::actor::Actor;
use std::collections::BTreeSet;

use crate::claim::{
    duplicate_key, free_text_key, Atom, ClaimType, FactRelease, Measure, StructuredValue, Value,
};
use crate::error::IntakeError;
use crate::ids::{ClaimId, PageId, SourceExtractionId, SourceVersionId};
use crate::intake::{
    intake, Content, Context, Draft, ExistingClaim, Proposal, QuoteDraft, Reason, Rejection,
    SourceMaterial, SourceOrigin, Stage,
};
use crate::lang::Vocabulary;
use crate::ports::Timestamp;

pub const SOURCE: &str = "Vorwort. Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.";
pub const QUOTE: &str = "Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt.";
pub const SECOND_QUOTE: &str = "Vorwort.";

pub fn vocabulary() -> &'static Vocabulary {
    static VOCABULARY: OnceLock<Vocabulary> = OnceLock::new();
    VOCABULARY.get_or_init(|| Vocabulary::builtin().unwrap())
}

pub fn now() -> Timestamp {
    Timestamp::from_unix_seconds(1_000_000)
}

pub fn version(n: u128) -> SourceVersionId {
    SourceVersionId::from_uuid(Uuid::from_u128(n))
}

/// The one extraction of [`version`] `n` in these tests.
pub fn extraction(n: u128) -> SourceExtractionId {
    SourceExtractionId::from_uuid(Uuid::from_u128(n))
}

pub fn claim_id(n: u128) -> ClaimId {
    ClaimId::from_uuid(Uuid::from_u128(n))
}

pub fn frame(n: u128) -> PageId {
    PageId::from_uuid(Uuid::from_u128(n))
}

pub fn source(n: u128, origin: SourceOrigin) -> SourceMaterial<'static> {
    SourceMaterial {
        version: version(n),
        extraction: extraction(n),
        text: SOURCE,
        language: "de",
        origin,
    }
}

pub fn pendulum(mass: f64) -> StructuredValue {
    StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Term("mass".into())),
        Value::Measure(Measure {
            value: mass,
            unit: "kg".into(),
            uncertainty: None,
        }),
    )
}

pub fn quote(text: &str) -> QuoteDraft {
    QuoteDraft {
        source_version: version(1),
        source_extraction: extraction(1),
        text: text.to_owned(),
        language: "de".to_owned(),
    }
}

pub fn draft(content: Content) -> Draft {
    Draft {
        claim_id: claim_id(100),
        page_id: frame(200),
        actor: Actor::User,
        ty: ClaimType::MeasuredValue,
        content,
        position: None,
        quotes: vec![quote(QUOTE)],
        frame_independent: true,
        frames: Vec::new(),
        derived: false,
        derived_from: Vec::new(),
        release: FactRelease::None,
    }
}

pub fn good() -> Draft {
    draft(Content::Structured(pendulum(0.5)))
}

pub fn context<'a>(
    sources: &'a [SourceMaterial<'a>],
    existing: &'a [ExistingClaim],
) -> Context<'a> {
    static NO_FRAMES: BTreeSet<PageId> = BTreeSet::new();
    Context {
        vocabulary: vocabulary(),
        sources,
        existing,
        compared: &[],
        candidates: &[],
        confirmed_frames: &NO_FRAMES,
        now: now(),
        device: "device-a",
    }
}

pub fn run_with(draft: Draft, existing: &[ExistingClaim]) -> Proposal {
    let sources = [source(1, SourceOrigin::External)];
    intake(&context(&sources, existing), draft)
}

pub fn run(draft: Draft) -> Proposal {
    run_with(draft, &[])
}

pub fn rejected_with(proposal: &Proposal) -> &Rejection {
    assert_eq!(proposal.stage(), Stage::Rejected, "{:?}", proposal.checks());
    proposal
        .rejection()
        .expect("a rejection carries its reason")
}

pub fn intake_reason(proposal: &Proposal) -> &IntakeError {
    match &rejected_with(proposal).reason {
        Reason::Intake(error) => error,
        other => panic!("expected an intake reason, got {other:?}"),
    }
}

pub fn existing(d: &Draft, id: u128, independent: bool, frames: &[u128]) -> ExistingClaim {
    let key = match &d.content {
        Content::Structured(value) => duplicate_key(vocabulary().units(), d.ty, value),
        Content::FreeText(text) => free_text_key(d.ty, text, d.free_text_position()),
    };
    ExistingClaim {
        id: claim_id(id),
        key,
        frame_independent: independent,
        frames: frames.iter().map(|f| frame(*f)).collect::<BTreeSet<_>>(),
    }
}
