//! Shared setup for the facade tests: a migrated in-memory database with two registered devices,
//! fake ports, and a German text source with a quote about a pendulum.

#![allow(dead_code)]

use std::sync::OnceLock;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimType, FactRelease, Measure, StructuredValue, Value};
use brain_core::credibility::Rules;
use brain_core::freshness::FreshnessPolicy;
use brain_core::ids::{ClaimId, PageId};
use brain_core::intake::Content;
use brain_core::lang::Vocabulary;
use brain_core::ports::{ClockPort, FetchMetadata, Fetched, Timestamp};
use brain_core::ports_fakes::{FakePdfText, FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};
use brain_core::settings::Settings;
use brain_kb::pages::add_page;
use brain_kb::propose::{propose, ProposalInput, ProposalOutcome, QuoteInput};
use brain_kb::sources::SourceRequest;
use brain_kb::Env;
use brain_store::db::Raw;
use brain_store::migrate;
use brain_store::source_repo::SourceType;
use brain_store::wiki_repo::{self, PageKind, Recorded};
use rusqlite::Connection;

/// The `known_devices` table of the brain-store tests, created before the shared migrations.
const KNOWN_DEVICES: &str = include_str!("../../../brain-store/tests/common/known_devices.sql");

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

pub fn db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn.execute_batch(KNOWN_DEVICES).unwrap();
    for migration in migrate::shared_migrations().unwrap() {
        conn.execute_batch(migration.sql).unwrap();
    }
    for device in [DEVICE, OTHER_DEVICE] {
        conn.execute(
            "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
            [device],
        )
        .unwrap();
    }
    conn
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

/// Moves the clock to the next second. Times are stored to the second, and checks recorded
/// within one second are ordered by kind, not by when they were made (T141m), so a test that
/// wants the latest check to win records it a second later.
pub fn next_second(world: &World) {
    world.clock.advance_seconds(1);
}

/// The physics wiki with the concept page "Pendel"; returns the page.
pub fn seed(conn: &mut Connection) -> PageId {
    add_page(conn, &Actor::User, "Physik", "Pendel", PageKind::Concept)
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

/// Proposes as the user and returns the new claim.
pub fn integrate(conn: &mut Connection, world: &World, input: ProposalInput) -> ClaimId {
    let outcome = propose(conn, &world.env(), &Actor::User, input).unwrap();
    new_claim(&outcome)
}

pub fn new_claim(outcome: &ProposalOutcome) -> ClaimId {
    match outcome.recorded {
        Recorded::NewClaim(id) => id,
        ref other => panic!("no new claim: {other:?} ({:?})", outcome.rejection),
    }
}

pub fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

/// Whether the claim carries the re-check mark.
pub fn marked_for_recheck(conn: &Connection, claim: ClaimId) -> bool {
    wiki_repo::claim(&mut Raw(conn), claim).unwrap().recheck
}
