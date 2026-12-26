//! The test world of the JSON views: a haex-crdt database and fake ports that serve
//! a German text source with a quote about a pendulum.

use std::collections::BTreeSet;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimType, FactRelease, Measure, StructuredValue, Value as Claim};
use brain_core::credibility::Rules;
use brain_core::freshness::FreshnessPolicy;
use brain_core::ids::PageId;
use brain_core::intake::Content;
use brain_core::lang::Vocabulary;
use brain_core::ports::{FetchMetadata, Fetched, Timestamp};
use brain_core::ports_fakes::{FakePdfText, FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};
use brain_core::settings::Settings;
use brain_store::db::Transactions;
use brain_store::source_repo::SourceType;
use brain_store::wiki_repo::{PageKind, Recorded};
use serde_json::Value;

use crate::pages::add_page;
use crate::propose::{propose, ProposalInput, ProposalOutcome, QuoteInput};
use crate::read::where_from;
use crate::sources::SourceRequest;
use crate::view::ClaimView;
use crate::Env;

pub const DEVICE: &str = "0b6c1a52-3f1e-4d34-9d3a-6c1b7e3c9a10";
pub const LOCATOR: &str = "notes/pendel.txt";
pub const SOURCE: &str = "Vorwort.\n\nEin mathematisches Pendel mit der Masse m = 0,50 kg wird ausgelenkt. Ende.\n\nNachwort.";
pub const QUOTE: &str = "Ein mathematisches Pendel mit der Masse m = 0,50 kg wird ausgelenkt.";
pub const START: i64 = 1_800_000_000;
pub const START_TEXT: &str = "2027-01-15T08:00:00Z";

pub fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix_seconds(seconds)
}

pub fn keys(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

pub fn set<'a>(names: &[&'a str]) -> BTreeSet<&'a str> {
    names.iter().copied().collect()
}

/// The haex-crdt test database of the brain-store tests, from its one file.
#[path = "../../../brain-store/tests/common/crdt_db.rs"]
mod crdt_db;

pub use crdt_db::TestDb;

/// A haex-crdt database with the device registered.
pub fn test_db() -> TestDb {
    TestDb::with_devices("kb-json", &[DEVICE])
}

/// Fake ports that serve the pendulum text.
pub struct World {
    permit: FakePermit,
    fetch: ScriptedFetch,
    pdf: FakePdfText,
    blobs: MemoryBlobs,
    clock: FixedClock,
    settings: Settings,
    vocabulary: Vocabulary,
    freshness: FreshnessPolicy,
    rules: Rules,
}

impl World {
    pub fn new() -> Self {
        let world = Self {
            permit: FakePermit::new(),
            fetch: ScriptedFetch::new(),
            pdf: FakePdfText::new(),
            blobs: MemoryBlobs::new(),
            clock: FixedClock::new(at(START)),
            settings: Settings::default(),
            vocabulary: Vocabulary::builtin().unwrap(),
            freshness: FreshnessPolicy::builtin().unwrap(),
            rules: Rules::builtin().unwrap(),
        };
        world.permit.allow(LOCATOR);
        world.serve(SOURCE);
        world
    }

    pub fn serve(&self, text: &str) {
        self.fetch.respond(
            LOCATOR,
            Fetched {
                bytes: text.as_bytes().to_vec(),
                metadata: FetchMetadata {
                    retrieved_from: LOCATOR.to_owned(),
                    content_type: Some("text/plain".into()),
                    revision: None,
                },
            },
        );
    }

    pub fn env(&self) -> Env<'_> {
        Env {
            permit: &self.permit,
            fetch: &self.fetch,
            pdf: &self.pdf,
            blobs: &self.blobs,
            clock: &self.clock,
            settings: &self.settings,
            vocabulary: &self.vocabulary,
            freshness: &self.freshness,
            rules: &self.rules,
            device: DEVICE,
        }
    }

    /// Proposes the pendulum claim on a new page "Pendel" as the user.
    pub fn propose(&self, test: &TestDb) -> ProposalOutcome {
        let page = test
            .write(|tx| add_page(tx, &Actor::User, "Physik", "Pendel", PageKind::Concept))
            .unwrap()
            .id;
        self.propose_mass(test, page, 0.5, QUOTE)
    }

    /// Proposes `kg` as the pendulum's mass on `page`, with `quote` from the served source.
    pub fn propose_mass(
        &self,
        test: &TestDb,
        page: PageId,
        kg: f64,
        quote: &str,
    ) -> ProposalOutcome {
        let input = ProposalInput {
            page,
            ty: ClaimType::MeasuredValue,
            content: Content::Structured(StructuredValue::new(
                Atom::Surface("Pendel".into()),
                Some(Atom::Term("mass".into())),
                Claim::Measure(Measure {
                    value: kg,
                    unit: "kg".into(),
                    uncertainty: None,
                }),
            )),
            position: None,
            quotes: vec![QuoteInput {
                source: request(),
                text: quote.to_owned(),
                language: "de".to_owned(),
            }],
            frame_independent: true,
            frames: Vec::new(),
            derived: false,
            derived_from: Vec::new(),
            release: FactRelease::None,
        };
        propose(test, &self.env(), &Actor::User, input).unwrap()
    }

    /// The integrated pendulum claim as `where_from` reads it.
    pub fn claim(&self, test: &TestDb) -> ClaimView {
        let outcome = self.propose(test);
        let Recorded::NewClaim(claim) = outcome.recorded else {
            panic!("no new claim: {:?}", outcome.rejection);
        };
        test.read(|db| where_from(db, &self.env(), &Actor::User, claim))
            .unwrap()
    }
}

pub fn request() -> SourceRequest {
    SourceRequest {
        locator: LOCATOR.to_owned(),
        ty: SourceType::TextFile,
        file: None,
    }
}
