//! Builders that run the real intake of `brain-core`, so the store is tested with the decisions
//! it will persist in production.

#![allow(dead_code)]

use std::sync::OnceLock;

use std::collections::BTreeSet;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimType, FactRelease, Measure, Position, StructuredValue, Value};
use brain_core::credibility::{Level, RatedBy, Rating};
use brain_core::ids::{BlobId, ClaimId, PageId, SourceExtractionId, SourceId, SourceVersionId};
use brain_core::intake::{
    intake, Content, Context, Draft, ExistingClaim, FrameBasis, FrameLink, Proposal, QuoteDraft,
    SourceMaterial, SourceOrigin, Stage,
};
use brain_core::lang::Vocabulary;
use brain_core::package::license::LicenseStatus;
use brain_core::ports::Timestamp;
use brain_core::quote::{evidence_excerpt, extraction_fingerprint, ExtractedText};
use brain_store::db::Transactions;
use brain_store::source_repo::{
    self, NewExtraction, NewSource, NewSourceVersion, SourceKind, SourceType, StoredBlob,
};
use brain_store::wiki_repo::{self, NewExpert, NewPage, PageKind, QuoteEvidence};
use uuid::Uuid;

use super::{TestDb, DEVICE};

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
pub fn seed_wiki(test: &TestDb) {
    test.write(|tx| {
        wiki_repo::create_expert_with_wiki(
            tx,
            &NewExpert {
                expert_id: uuid(1),
                wiki_id: uuid(2),
                name: "Physik",
                domain_description: "Mechanik und Schwingungen",
            },
        )
    })
    .unwrap();
    for (id, title, kind) in [
        (PAGE, "Pendel", PageKind::Concept),
        (FRAME, "SI-Einheiten", PageKind::Frame),
    ] {
        test.write(|tx| {
            wiki_repo::add_page(
                tx,
                &NewPage {
                    id: page_id(id),
                    wiki_id: uuid(2),
                    title,
                    kind,
                },
            )
        })
        .unwrap();
    }
}

pub fn unknown_license() -> LicenseStatus {
    LicenseStatus::Unknown
}

pub fn add_source(test: &TestDb, n: u128, locator: &str) -> SourceId {
    add_source_keeping(test, n, locator, false)
}

/// A source whose user asked to keep full copies.
pub fn add_kept_source(test: &TestDb, n: u128, locator: &str) -> SourceId {
    add_source_keeping(test, n, locator, true)
}

fn add_source_keeping(test: &TestDb, n: u128, locator: &str, keep: bool) -> SourceId {
    let id = source_id(n);
    test.write(|tx| {
        source_repo::add_source(
            tx,
            &NewSource {
                id,
                locator,
                kind: SourceKind::Primary,
                ty: SourceType::TextFile,
                publisher_id: None,
                license: &unknown_license(),
                license_text_ref: None,
                keep_full_copy: keep,
            },
        )
    })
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

/// The extractor version the fixtures record for a plain text.
pub const EXTRACTOR: &str = "plain-text/1 (utf-8)";

/// Fingerprints `bytes` as a plain-text version of `source`, records the extraction of their
/// text, and returns the version id.
pub fn add_version(test: &TestDb, source: SourceId, bytes: &[u8]) -> SourceVersionId {
    let version = test
        .write(|tx| {
            source_repo::add_source_version(
                tx,
                &NewSourceVersion {
                    source_id: source,
                    archive_hash: BlobId::of(bytes),
                    byte_size: Some(bytes.len() as u64),
                    content_type: Some("text/plain"),
                    retrieved_at: at(500_000),
                    retrieved_from: "file:notes.txt",
                    acquired_on_device: DEVICE,
                    revision: None,
                    page_count: None,
                },
            )
        })
        .unwrap()
        .id;
    add_extraction(test, version, &String::from_utf8_lossy(bytes));
    version
}

/// Records `bytes` as the full copy of `version`, with no separate text.
pub fn add_full_copy(test: &TestDb, version: SourceVersionId, bytes: &[u8]) -> BlobId {
    let (hash, original) = blob_of(bytes);
    test.write(|tx| {
        source_repo::add_full_copy(
            tx,
            &source_repo::NewFullCopy {
                source_version: version,
                original: &original,
                texts: &[],
                requested_at: at(500_000),
                made_on_device: DEVICE,
            },
        )
    })
    .unwrap();
    hash
}

/// Records the extraction of `text` from `version` and returns its id.
pub fn add_extraction(test: &TestDb, version: SourceVersionId, text: &str) -> SourceExtractionId {
    let fingerprint = extraction_fingerprint(&ExtractedText::new(text), EXTRACTOR).unwrap();
    test.write(|tx| {
        source_repo::add_extraction(
            tx,
            &NewExtraction {
                source_version: version,
                path: None,
                fingerprint: &fingerprint,
            },
        )
    })
    .unwrap()
}

/// The id [`add_extraction`] records for `text` of `version`.
pub fn extraction_of(version: SourceVersionId, text: &str) -> SourceExtractionId {
    let fingerprint = extraction_fingerprint(&ExtractedText::new(text), EXTRACTOR).unwrap();
    SourceExtractionId::derive(&version, None, &fingerprint)
}

/// The extraction, excerpt and page of every quote `proposal` accepted from `SOURCE_TEXT`, as
/// [`add_version`] recorded its extraction.
pub fn evidence(proposal: &Proposal) -> Vec<QuoteEvidence> {
    evidence_in(SOURCE_TEXT, proposal)
}

/// [`evidence`] for quotes accepted from `source_text`.
pub fn evidence_in(source_text: &str, proposal: &Proposal) -> Vec<QuoteEvidence> {
    let text = ExtractedText::new(source_text);
    let fingerprint = extraction_fingerprint(&text, EXTRACTOR).unwrap();
    let rules = &vocabulary().language("de").unwrap().sentences;
    proposal
        .checked()
        .map(|checked| checked.quotes.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|quote| QuoteEvidence {
            quote: quote.id,
            extraction: SourceExtractionId::derive(&quote.source_version, None, &fingerprint),
            excerpt: evidence_excerpt(&text, quote.verified.normalized_span(), rules).unwrap(),
            page: None,
        })
        .collect()
}

/// A source with one version holding `SOURCE_TEXT`.
pub fn seed_source(test: &TestDb) -> SourceVersionId {
    let source = add_source(test, 10, "file:notes.txt");
    add_version(test, source, SOURCE_TEXT.as_bytes())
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
            source_extraction: extraction_of(version, SOURCE_TEXT),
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
    check_in(version, SOURCE_TEXT, draft, existing)
}

/// [`check`] against `text` as the archived text of `version`.
pub fn check_in(
    version: SourceVersionId,
    text: &str,
    draft: Draft,
    existing: &[ExistingClaim],
) -> Proposal {
    check_against(version, extraction_of(version, text), text, draft, existing)
}

/// [`check_in`] with the draft's quotes taken from `text` as the extraction `extraction` of
/// `version`.
pub fn check_against(
    version: SourceVersionId,
    extraction: SourceExtractionId,
    text: &str,
    draft: Draft,
    existing: &[ExistingClaim],
) -> Proposal {
    let mut draft = draft;
    for quote in &mut draft.quotes {
        quote.source_extraction = extraction;
    }
    let sources = [SourceMaterial {
        version,
        extraction,
        text,
        language: "de",
        origin: SourceOrigin::External,
    }];
    let ctx = Context {
        vocabulary: vocabulary(),
        sources: &sources,
        existing,
        compared: &[],
        candidates: &[],
        confirmed_frames: &BTreeSet::new(),
        now: now(),
        device: DEVICE,
    };
    intake(&ctx, draft)
}

/// A proposal that passed the checks and was integrated by the user.
pub fn integrated(version: SourceVersionId, draft: Draft, existing: &[ExistingClaim]) -> Proposal {
    integrated_in(version, SOURCE_TEXT, draft, existing)
}

/// [`integrated`] against `text` as the archived text of `version`.
pub fn integrated_in(
    version: SourceVersionId,
    text: &str,
    draft: Draft,
    existing: &[ExistingClaim],
) -> Proposal {
    let mut proposal = check_in(version, text, draft, existing);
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

fn record_integrated(test: &TestDb, version: SourceVersionId, draft: Draft, n: u128) -> ClaimId {
    let id = draft.claim_id;
    let proposal = integrated(version, draft, &[]);
    let evidence = evidence(&proposal);
    test.write(|tx| {
        wiki_repo::record_decision(
            tx,
            vocabulary().units(),
            &wiki_repo::IntakeRecord {
                proposal_id: uuid(5_000 + n),
                revision_id: uuid(6_000 + n),
                proposal: &proposal,
                evidence: &evidence,
                extractions: &[],
                model: Default::default(),
                at: now(),
            },
        )
    })
    .unwrap();
    id
}

/// An integrated structured claim about the pendulum's mass.
pub fn add_structured_claim(
    test: &TestDb,
    version: SourceVersionId,
    n: u128,
    mass: f64,
) -> ClaimId {
    let draft = draft(version, n, Content::Structured(pendulum(mass)));
    record_integrated(test, version, draft, n)
}

/// An integrated free-text opinion with the given text.
pub fn add_free_text_claim(
    test: &TestDb,
    version: SourceVersionId,
    n: u128,
    text: &str,
) -> ClaimId {
    let mut draft = free_text_position(version, n);
    draft.content = Content::FreeText(text.to_owned());
    record_integrated(test, version, draft, n)
}

pub fn units() -> &'static brain_core::lang::UnitTable {
    vocabulary().units()
}

/// Persists the decision of `proposal` under proposal id `n`.
pub fn record(
    test: &TestDb,
    n: u128,
    proposal: &Proposal,
) -> Result<wiki_repo::Recorded, brain_store::StoreError> {
    record_in(test, n, proposal, SOURCE_TEXT)
}

/// [`record`] for quotes accepted from `source_text`.
pub fn record_in(
    test: &TestDb,
    n: u128,
    proposal: &Proposal,
    source_text: &str,
) -> Result<wiki_repo::Recorded, brain_store::StoreError> {
    let evidence = evidence_in(source_text, proposal);
    test.write(|tx| {
        wiki_repo::record_decision(
            tx,
            units(),
            &wiki_repo::IntakeRecord {
                proposal_id: uuid(n),
                revision_id: uuid(n + 1_000),
                proposal,
                evidence: &evidence,
                extractions: &[],
                model: Default::default(),
                at: now(),
            },
        )
    })
}

/// A database with the expert, wiki and pages, and a source version holding `SOURCE_TEXT`.
pub fn seeded() -> (TestDb, SourceVersionId) {
    let test = super::test_db();
    seed_wiki(&test);
    let version = seed_source(&test);
    (test, version)
}
