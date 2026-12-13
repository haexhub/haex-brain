//! Builders that run the real intake of `brain-core`, so the store is tested with the decisions
//! it will persist in production.

#![allow(dead_code)]

use std::sync::OnceLock;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimType, FactRelease, Measure, Position, StructuredValue, Value};
use brain_core::credibility::{Level, RatedBy, Rating};
use brain_core::ids::{BlobId, ClaimId, PageId, SourceId, SourceVersionId};
use brain_core::intake::{
    intake, Content, Context, Draft, ExistingClaim, FrameBasis, FrameLink, Proposal, QuoteDraft,
    SourceMaterial, SourceOrigin, Stage,
};
use brain_core::lang::Vocabulary;
use brain_core::package::license::LicenseStatus;
use brain_core::ports::Timestamp;
use brain_store::source_repo::{
    self, NewSource, NewSourceVersion, SourceKind, SourceType, StoredBlob,
};
use brain_store::wiki_repo::{self, NewExpert, NewPage, PageKind};
use rusqlite::Connection;
use uuid::Uuid;

use super::DEVICE;

pub const SOURCE_TEXT: &str = "Vorwort. Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.";
pub const QUOTE: &str = "Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt.";
pub const OTHER_QUOTE: &str = "Vorwort.";

pub fn vocabulary() -> &'static Vocabulary {
    static VOCABULARY: OnceLock<Vocabulary> = OnceLock::new();
    VOCABULARY.get_or_init(|| Vocabulary::builtin().unwrap())
}

pub fn uuid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

pub fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix_seconds(seconds)
}

pub fn now() -> Timestamp {
    at(1_000_000)
}

pub fn claim_id(n: u128) -> ClaimId {
    ClaimId::from_uuid(uuid(n))
}

pub fn page_id(n: u128) -> PageId {
    PageId::from_uuid(uuid(n))
}

pub fn source_id(n: u128) -> SourceId {
    SourceId::from_uuid(uuid(n))
}

pub const PAGE: u128 = 200;
pub const FRAME: u128 = 201;

/// An expert with its wiki, a concept page and a frame page.
pub fn seed_wiki(conn: &mut Connection) {
    wiki_repo::create_expert_with_wiki(
        conn,
        &NewExpert {
            expert_id: uuid(1),
            wiki_id: uuid(2),
            name: "Physik",
            domain_description: "Mechanik und Schwingungen",
        },
    )
    .unwrap();
    for (id, title, kind) in [
        (PAGE, "Pendel", PageKind::Concept),
        (FRAME, "SI-Einheiten", PageKind::Frame),
    ] {
        wiki_repo::add_page(
            conn,
            &NewPage {
                id: page_id(id),
                wiki_id: uuid(2),
                title,
                kind,
            },
        )
        .unwrap();
    }
}

pub fn unknown_license() -> LicenseStatus {
    LicenseStatus::Unknown
}

pub fn add_source(conn: &Connection, n: u128, locator: &str) -> SourceId {
    let id = source_id(n);
    source_repo::add_source(
        conn,
        &NewSource {
            id,
            locator,
            kind: SourceKind::Primary,
            ty: SourceType::TextFile,
            publisher_id: None,
            license: &unknown_license(),
            license_text_ref: None,
        },
    )
    .unwrap();
    id
}

pub fn blob_of(bytes: &[u8]) -> (BlobId, StoredBlob) {
    let hash = BlobId::of(bytes);
    let blob = StoredBlob {
        hash: hash.clone(),
        size: bytes.len() as u64,
    };
    (hash, blob)
}

/// Archives `bytes` as a version of `source` and returns its id.
pub fn add_version(conn: &Connection, source: SourceId, bytes: &[u8]) -> SourceVersionId {
    let (_, original) = blob_of(bytes);
    source_repo::add_source_version(
        conn,
        &NewSourceVersion {
            source_id: source,
            original,
            text: None,
            retrieved_at: at(500_000),
            retrieved_from: "file:notes.txt",
            acquired_on_device: DEVICE,
            revision: None,
            extractor_version: None,
        },
    )
    .unwrap()
    .id
}

/// A source with one version holding `SOURCE_TEXT`.
pub fn seed_source(conn: &Connection) -> SourceVersionId {
    let source = add_source(conn, 10, "file:notes.txt");
    add_version(conn, source, SOURCE_TEXT.as_bytes())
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

/// The pendulum's length as the same quote states it.
pub fn pendulum_length() -> StructuredValue {
    StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Surface("Länge".into())),
        Value::Measure(Measure {
            value: 1.0,
            unit: "m".into(),
            uncertainty: None,
        }),
    )
}

pub fn draft(version: SourceVersionId, claim: u128, content: Content) -> Draft {
    Draft {
        claim_id: claim_id(claim),
        page_id: page_id(PAGE),
        actor: Actor::User,
        ty: ClaimType::MeasuredValue,
        content,
        position: None,
        quotes: vec![QuoteDraft {
            source_version: version,
            text: QUOTE.to_owned(),
            language: "de".to_owned(),
        }],
        frame_independent: true,
        frames: Vec::new(),
        derived: false,
        derived_from: Vec::new(),
        release: FactRelease::None,
    }
}

pub fn with_frame(mut draft: Draft) -> Draft {
    draft.frame_independent = false;
    draft.frames = vec![FrameLink {
        frame: page_id(FRAME),
        basis: FrameBasis::StatedBySource,
    }];
    draft
}

pub fn free_text_position(version: SourceVersionId, claim: u128) -> Draft {
    let mut draft = draft(
        version,
        claim,
        Content::FreeText("Ein Pendel ist ein schönes Gerät.".into()),
    );
    draft.ty = ClaimType::Opinion;
    draft.position = Some(Position {
        holder: "Autor".into(),
        given_on: None,
    });
    draft
}

/// Runs the checks of `brain-core` against the archived text of `version`.
pub fn check(version: SourceVersionId, draft: Draft, existing: &[ExistingClaim]) -> Proposal {
    let sources = [SourceMaterial {
        version,
        text: SOURCE_TEXT,
        language: "de",
        origin: SourceOrigin::External,
    }];
    let ctx = Context {
        vocabulary: vocabulary(),
        sources: &sources,
        existing,
        now: now(),
        device: DEVICE,
    };
    intake(&ctx, draft)
}

/// A proposal that passed the checks and was integrated by the user.
pub fn integrated(version: SourceVersionId, draft: Draft, existing: &[ExistingClaim]) -> Proposal {
    let mut proposal = check(version, draft, existing);
    assert_eq!(
        proposal.stage(),
        Stage::Checked,
        "{:?}",
        proposal.rejection()
    );
    proposal.integrate(&Actor::User, now()).unwrap();
    proposal
}

pub fn user_rating(level: Level, reason: &str, seconds: i64) -> Rating {
    Rating {
        level,
        at: at(seconds),
        set_by: RatedBy::User,
        reasons: vec![reason.to_owned()],
    }
}

fn record_integrated(
    conn: &mut Connection,
    version: SourceVersionId,
    draft: Draft,
    n: u128,
) -> ClaimId {
    let id = draft.claim_id;
    let proposal = integrated(version, draft, &[]);
    wiki_repo::record_decision(
        conn,
        vocabulary().units(),
        &wiki_repo::IntakeRecord {
            proposal_id: uuid(5_000 + n),
            revision_id: uuid(6_000 + n),
            proposal: &proposal,
            at: now(),
        },
    )
    .unwrap();
    id
}

/// An integrated structured claim about the pendulum's mass.
pub fn add_structured_claim(
    conn: &mut Connection,
    version: SourceVersionId,
    n: u128,
    mass: f64,
) -> ClaimId {
    let draft = draft(version, n, Content::Structured(pendulum(mass)));
    record_integrated(conn, version, draft, n)
}

/// An integrated free-text opinion with the given text.
pub fn add_free_text_claim(
    conn: &mut Connection,
    version: SourceVersionId,
    n: u128,
    text: &str,
) -> ClaimId {
    let mut draft = free_text_position(version, n);
    draft.content = Content::FreeText(text.to_owned());
    record_integrated(conn, version, draft, n)
}

pub fn units() -> &'static brain_core::lang::UnitTable {
    vocabulary().units()
}

/// Persists the decision of `proposal` under proposal id `n`.
pub fn record(
    conn: &mut Connection,
    n: u128,
    proposal: &Proposal,
) -> Result<wiki_repo::Recorded, brain_store::StoreError> {
    wiki_repo::record_decision(
        conn,
        units(),
        &wiki_repo::IntakeRecord {
            proposal_id: uuid(n),
            revision_id: uuid(n + 1_000),
            proposal,
            at: now(),
        },
    )
}

/// A database with the expert, wiki and pages, and a source version holding `SOURCE_TEXT`.
pub fn seeded() -> (Connection, SourceVersionId) {
    let mut conn = super::db();
    seed_wiki(&mut conn);
    let version = seed_source(&conn);
    (conn, version)
}
