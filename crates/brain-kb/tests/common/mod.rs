//! Shared setup for the facade tests: a haex-crdt database with two registered devices, fake
//! ports, and a German text source with a quote about a pendulum.

#![allow(dead_code)]

use std::sync::OnceLock;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimType, FactRelease, Measure, Position, StructuredValue, Value};
use brain_core::credibility::Rules;
use brain_core::freshness::FreshnessPolicy;
use brain_core::ids::{ClaimId, PageId, PageVersionId};
use brain_core::intake::Content;
use brain_core::lang::Vocabulary;
use brain_core::page_text::parse;
use brain_core::ports::{ClockPort, FetchMetadata, Fetched, Timestamp};
use brain_core::ports_fakes::{FakePdfText, FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};
use brain_core::settings::Settings;
use brain_kb::pages::add_page;
use brain_kb::propose::{propose, ProposalInput, ProposalOutcome, QuoteInput};
use brain_kb::sources::SourceRequest;
use brain_kb::Env;
use brain_store::db::Transactions;
use brain_store::source_repo::SourceType;
use brain_store::wiki_repo::{self, Author, NewPageVersion, PageKind, Recorded};
use uuid::Uuid;

/// The haex-crdt test database of the brain-store tests, from its one file.
#[path = "../../../brain-store/tests/common/crdt_db.rs"]
mod crdt_db;

pub mod page_wiki;

pub use crdt_db::TestDb;

pub const DEVICE: &str = "0b6c1a52-3f1e-4d34-9d3a-6c1b7e3c9a10";
pub const OTHER_DEVICE: &str = "5f0e0c8a-9a52-4a0e-8c2f-0a5d9d5f7b11";

pub const LOCATOR: &str = "notes/pendel.txt";
pub const SOURCE_TEXT: &str = "Vorwort.\n\nEin mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.\n\nNachwort.";
pub const QUOTE: &str = "Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt.";
/// The paragraph that holds the quote: its evidence excerpt.
pub const PARAGRAPH: &str = "Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.";

pub const DAY: i64 = 86_400;
pub const START: i64 = 1_800_000_000;

pub fn vocabulary() -> &'static Vocabulary {
    static VOCABULARY: OnceLock<Vocabulary> = OnceLock::new();
    VOCABULARY.get_or_init(|| Vocabulary::builtin().unwrap())
}

/// A haex-crdt database with two registered devices.
pub fn test_db() -> TestDb {
    TestDb::with_devices("kb", &[DEVICE, OTHER_DEVICE])
}

/// The ports and data one test runs against.
pub struct World {
    pub permit: FakePermit,
    pub fetch: ScriptedFetch,
    pub pdf: FakePdfText,
    pub blobs: MemoryBlobs,
    pub clock: FixedClock,
    pub settings: Settings,
    pub freshness: FreshnessPolicy,
    pub rules: Rules,
}

impl World {
    /// The pendulum text is permitted and answers with `SOURCE_TEXT`.
    pub fn new() -> Self {
        let world = Self {
            permit: FakePermit::new(),
            fetch: ScriptedFetch::new(),
            pdf: FakePdfText::new(),
            blobs: MemoryBlobs::new(),
            clock: FixedClock::new(Timestamp::from_unix_seconds(START)),
            settings: Settings::default(),
            freshness: FreshnessPolicy::builtin().unwrap(),
            rules: Rules::builtin().unwrap(),
        };
        world.permit.allow(LOCATOR);
        world.serve(LOCATOR, SOURCE_TEXT);
        world
    }

    pub fn env(&self) -> Env<'_> {
        self.env_on(DEVICE)
    }

    pub fn env_on<'a>(&'a self, device: &'a str) -> Env<'a> {
        Env {
            permit: &self.permit,
            fetch: &self.fetch,
            pdf: &self.pdf,
            blobs: &self.blobs,
            clock: &self.clock,
            settings: &self.settings,
            vocabulary: vocabulary(),
            freshness: &self.freshness,
            rules: &self.rules,
            device,
        }
    }

    pub fn serve(&self, locator: &str, text: &str) {
        self.fetch.respond(
            locator,
            Fetched {
                bytes: text.as_bytes().to_vec(),
                metadata: FetchMetadata {
                    retrieved_from: locator.to_owned(),
                    content_type: Some("text/plain".into()),
                    revision: None,
                },
            },
        );
    }

    pub fn clock_now(&self) -> Timestamp {
        self.clock.now()
    }

    pub fn advance_days(&self, days: i64) {
        self.clock.advance_seconds(days * DAY);
    }
}

/// The physics wiki with the concept page "Pendel"; returns the page.
pub fn seed(test: &TestDb) -> PageId {
    test.write(|tx| add_page(tx, &Actor::User, "Physik", "Pendel", PageKind::Concept))
        .unwrap()
        .id
}

pub fn text_source(locator: &str) -> SourceRequest {
    SourceRequest {
        locator: locator.to_owned(),
        ty: SourceType::TextFile,
        file: None,
    }
}

pub fn mass(kg: f64) -> StructuredValue {
    StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Term("mass".into())),
        Value::Measure(Measure {
            value: kg,
            unit: "kg".into(),
            uncertainty: None,
        }),
    )
}

/// A structured, frame-independent claim of the pendulum's mass with `QUOTE` from `LOCATOR`.
pub fn pendulum(page: PageId) -> ProposalInput {
    ProposalInput {
        page,
        ty: ClaimType::MeasuredValue,
        content: Content::Structured(mass(0.5)),
        position: None,
        quotes: vec![QuoteInput {
            source: text_source(LOCATOR),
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

/// The pendulum's length, from the same source as its mass.
pub fn length(page: PageId) -> ProposalInput {
    let mut input = pendulum(page);
    input.content = Content::Structured(StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Surface("Länge".into())),
        Value::Measure(Measure {
            value: 1.0,
            unit: "m".into(),
            uncertainty: None,
        }),
    ));
    input
}

pub const CART: &str = "notes/wagen.txt";
pub const CART_QUOTE: &str = "Der Wagen hat die Masse m = 2,00 kg.";

/// A second claim on `page`, the mass of a cart from its own source.
pub fn cart(world: &World, page: PageId) -> ProposalInput {
    world.permit.allow(CART);
    world.serve(CART, CART_QUOTE);
    let mut input = pendulum(page);
    input.content = Content::Structured(StructuredValue::new(
        Atom::Surface("Wagen".into()),
        Some(Atom::Term("mass".into())),
        Value::Measure(Measure {
            value: 2.0,
            unit: "kg".into(),
            uncertainty: None,
        }),
    ));
    input.quotes[0].source = text_source(CART);
    input.quotes[0].text = CART_QUOTE.to_owned();
    input
}

/// Another text that gives the mass of the same pendulum as `text` says, in kg.
pub fn weighed(world: &World, page: PageId, locator: &str, text: &str, kg: f64) -> ProposalInput {
    world.permit.allow(locator);
    let quote = format!("Das Pendel hat die Masse m = {text} kg.");
    world.serve(locator, &quote);
    let mut input = pendulum(page);
    input.content = Content::Structured(mass(kg));
    input.quotes[0].source = text_source(locator);
    input.quotes[0].text = quote;
    input
}

pub fn opinion(
    world: &World,
    page: PageId,
    locator: &str,
    holder: &str,
    text: &str,
) -> ProposalInput {
    world.permit.allow(locator);
    world.serve(locator, text);
    let mut input = pendulum(page);
    input.ty = ClaimType::Opinion;
    input.content = Content::FreeText(text.to_owned());
    input.position = Some(Position {
        holder: holder.to_owned(),
        given_on: None,
    });
    input.quotes[0].source = text_source(locator);
    input.quotes[0].text = text.to_owned();
    input
}

/// Proposes as the user and returns the new claim.
pub fn integrate(test: &TestDb, world: &World, input: ProposalInput) -> ClaimId {
    let outcome = propose(test, &world.env(), &Actor::User, input).unwrap();
    new_claim(&outcome)
}

pub fn new_claim(outcome: &ProposalOutcome) -> ClaimId {
    match outcome.recorded {
        Recorded::NewClaim(id) => id,
        ref other => panic!("no new claim: {other:?} ({:?})", outcome.rejection),
    }
}

pub fn count(test: &TestDb, sql: &str) -> i64 {
    test.count(sql, &[])
}

/// Whether the claim carries the re-check mark.
pub fn marked_for_recheck(test: &TestDb, claim: ClaimId) -> bool {
    test.read(|db| wiki_repo::claim(db, claim)).unwrap().recheck
}

/// The one quote origin of a claim view.
pub fn only_origin(view: &brain_kb::view::ClaimView) -> &brain_kb::view::QuoteOrigin {
    let origins: Vec<&brain_kb::view::QuoteOrigin> = view.origins().collect();
    assert_eq!(origins.len(), 1);
    origins[0]
}

/// Appends a version of `page` with `text`, a child of `parent`.
pub fn page_version(
    test: &TestDb,
    page: PageId,
    n: u128,
    parent: Option<u128>,
    text: &str,
) -> Uuid {
    let rules = &vocabulary().language("de").unwrap().sentences;
    let parsed = parse(text, rules).unwrap();
    let parents: Vec<PageVersionId> = parent
        .iter()
        .map(|p| PageVersionId::from_uuid(Uuid::from_u128(*p)))
        .collect();
    test.write(|tx| {
        wiki_repo::append_page_version(
            tx,
            &NewPageVersion {
                id: PageVersionId::from_uuid(Uuid::from_u128(n)),
                page_id: page,
                parents: &parents,
                text,
                parsed: &parsed,
                author: Author::User,
                reason: "edit",
                at: Timestamp::from_unix_seconds(1_000_000 + n as i64),
            },
        )
    })
    .unwrap();
    Uuid::from_u128(n)
}
