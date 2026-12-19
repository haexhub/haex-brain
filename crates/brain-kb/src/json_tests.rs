use std::collections::BTreeSet;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimType, FactRelease, Measure, StructuredValue, Value as Claim};
use brain_core::credibility::{Level, Rules};
use brain_core::freshness::FreshnessPolicy;
use brain_core::ids::{BlobId, SourceVersionId};
use brain_core::lang::Vocabulary;
use brain_core::ports::{FetchMetadata, Fetched};
use brain_core::ports_fakes::{FakePdfText, FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};
use brain_core::recheck::VerifiedBy;
use brain_core::settings::Settings;
use brain_store::archive_report::Holder;
use brain_store::migrate;
use brain_store::source_repo::SourceType;
use brain_store::wiki_repo::{PageKind, Recorded};
use rusqlite::Connection;

use super::*;
use crate::full_copy::keep_full_copy;
use crate::pages::add_page;
use crate::propose::{propose, ProposalInput, QuoteInput};
use crate::read::{quote_origin, where_from};
use crate::sources::{add_source, SourceRequest};
use crate::Env;

const DEVICE: &str = "0b6c1a52-3f1e-4d34-9d3a-6c1b7e3c9a10";
const LOCATOR: &str = "notes/pendel.txt";
const SOURCE: &str = "Vorwort.\n\nEin mathematisches Pendel mit der Masse m = 0,50 kg wird ausgelenkt. Ende.\n\nNachwort.";
const QUOTE: &str = "Ein mathematisches Pendel mit der Masse m = 0,50 kg wird ausgelenkt.";
const START: i64 = 1_800_000_000;
const START_TEXT: &str = "2027-01-15T08:00:00Z";

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix_seconds(seconds)
}

fn keys(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

fn set<'a>(names: &[&'a str]) -> BTreeSet<&'a str> {
    names.iter().copied().collect()
}

fn verification() -> LastVerification {
    LastVerification {
        at: at(START),
        device: "gerät".into(),
        version: SourceVersionId::from_uuid(uuid::Uuid::nil()),
        archive_hash: BlobId::of(b"v1"),
        by: VerifiedBy::Intake,
    }
}

fn db() -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    migrate::apply_cli_known_devices(&conn).unwrap();
    migrate::migrate(&mut conn, &migrate::shared_migrations().unwrap()).unwrap();
    conn.execute(
        "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
        [DEVICE],
    )
    .unwrap();
    conn
}

/// Fake ports that serve the pendulum text.
struct World {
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
    fn new() -> Self {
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

    fn serve(&self, text: &str) {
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

    fn env(&self) -> Env<'_> {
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

    /// The integrated pendulum claim as `where_from` reads it.
    fn claim(&self, conn: &mut Connection) -> ClaimView {
        let page = add_page(conn, &Actor::User, "Physik", "Pendel", PageKind::Concept)
            .unwrap()
            .id;
        let input = ProposalInput {
            page,
            ty: ClaimType::MeasuredValue,
            content: Content::Structured(StructuredValue::new(
                Atom::Surface("Pendel".into()),
                Some(Atom::Term("mass".into())),
                Claim::Measure(Measure {
                    value: 0.5,
                    unit: "kg".into(),
                    uncertainty: None,
                }),
            )),
            position: None,
            quotes: vec![QuoteInput {
                source: request(),
                text: QUOTE.to_owned(),
                language: "de".to_owned(),
            }],
            frame_independent: true,
            frames: Vec::new(),
            derived: false,
            derived_from: Vec::new(),
            release: FactRelease::None,
        };
        let outcome = propose(conn, &self.env(), &Actor::User, input).unwrap();
        let Recorded::NewClaim(claim) = outcome.recorded else {
            panic!("no new claim: {:?}", outcome.rejection);
        };
        where_from(conn, &self.env(), &Actor::User, claim).unwrap()
    }
}

fn request() -> SourceRequest {
    SourceRequest {
        locator: LOCATOR.to_owned(),
        ty: SourceType::TextFile,
        file: None,
    }
}

#[test]
fn enum_values_use_their_serde_names() {
    assert_eq!(name(&ClaimType::MeasuredValue), "measured_value");
}

#[test]
fn an_unreachable_source_reads_as_the_last_verification_and_no_longer_reachable() {
    let state = RecheckState::Unreachable {
        last_success: verification(),
        attempted_at: at(1_900_000_000),
    };
    assert_eq!(
        recheck_text(&state),
        format!(
            "verified on {START_TEXT} against version {}, original no longer reachable",
            BlobId::of(b"v1")
        )
    );
}

#[test]
fn a_changed_source_names_the_new_version_and_the_last_verification() {
    let state = RecheckState::ToBeRechecked {
        reason: RecheckReason::SourceChanged {
            archive_hash: BlobId::of(b"v2"),
        },
        at: at(1_900_000_000),
        last_success: verification(),
    };
    let text = recheck_text(&state);
    assert!(text.starts_with("to be rechecked since "), "{text}");
    assert!(text.contains(&format!("source changed to version {}", BlobId::of(b"v2"))));
    assert!(text.contains(&format!("against version {}", BlobId::of(b"v1"))));
}

#[test]
fn freshness_names_its_state_and_its_date() {
    assert_eq!(
        freshness_json(&Freshness::Fresh {
            until: Some(at(START))
        }),
        json!({ "state": "fresh", "until": START_TEXT })
    );
    assert_eq!(
        freshness_json(&Freshness::Fresh { until: None }),
        json!({ "state": "fresh", "until": null })
    );
    assert_eq!(
        freshness_json(&Freshness::Expired { since: at(START) }),
        json!({ "state": "expired", "since": START_TEXT })
    );
}

#[test]
fn warnings_read_as_sentences() {
    let expired = Warning::Expired { since: at(START) };
    assert_eq!(
        warning_text(&expired),
        format!("expired since {START_TEXT}")
    );
    assert_eq!(warning_text(&Warning::ToBeRechecked), "to be rechecked");
}

#[test]
fn a_full_copy_location_names_its_holders_or_when_it_was_last_confirmed() {
    let known = ArchiveLocation::Known {
        holders: vec![Holder {
            device: DEVICE.into(),
            checked_at: at(START),
        }],
    };
    assert_eq!(
        location_text(&known),
        format!("held by {DEVICE} (reported {START_TEXT})")
    );
    let confirmed = ArchiveLocation::Unknown {
        last_checked: Some(at(START)),
    };
    assert_eq!(
        location_text(&confirmed),
        format!("location unknown, last confirmed {START_TEXT}")
    );
    let unknown = ArchiveLocation::Unknown { last_checked: None };
    assert_eq!(location_text(&unknown), "location unknown");
}

fn marker() -> RemovedMarker {
    RemovedMarker {
        id: "v-1".into(),
        kind: "source_version".into(),
        removed_at: at(START),
        reason: "Test".into(),
    }
}

#[test]
fn removed_content_is_shown_as_removed_with_its_reason() {
    assert_eq!(
        removed_json(&marker()),
        json!({ "removed": {
            "id": "v-1", "kind": "source_version", "removed_at": START_TEXT, "reason": "Test",
        }})
    );
}

#[test]
fn a_recheck_of_a_removed_quote_names_only_the_marker() {
    assert_eq!(
        recheck_json(&QuoteView::Removed(marker())),
        json!({ "removed": { "id": "v-1", "kind": "source_version" } })
    );
}

#[test]
fn a_rating_names_who_set_it_and_the_rule() {
    let user = Rating::by_user(Level::High, &["peer reviewed".to_owned()], at(START)).unwrap();
    assert_eq!(
        rating_json(&user),
        json!({
            "level": "high", "set_by": "user", "rule_id": null,
            "reasons": ["peer reviewed"], "at": START_TEXT,
        })
    );
    let rule = Rating {
        level: Level::Low,
        at: at(START),
        set_by: RatedBy::Rule("forum".into()),
        reasons: vec!["forum post".into()],
    };
    assert_eq!(rating_json(&rule)["set_by"], "rule");
    assert_eq!(rating_json(&rule)["rule_id"], "forum");

    let source = SourceId::from_uuid(uuid::Uuid::nil());
    let rated = SourceRating {
        rating: user.clone(),
        history: vec![rule.clone(), user.clone()],
    };
    assert_eq!(
        source_rating_json(source, &rated),
        json!({
            "source": source.to_string(),
            "rating": rating_json(&user),
            "history": [rating_json(&rule), rating_json(&user)],
        })
    );
}

#[test]
fn a_full_copy_outcome_says_whether_a_copy_was_made_and_for_which_version() {
    let version = SourceVersionId::from_uuid(uuid::Uuid::nil());
    let original = BlobId::of(b"v2");
    assert_eq!(
        full_copy_json(&FullCopyOutcome::Kept {
            version,
            original: original.clone()
        }),
        json!({ "made": true, "version": version.to_string(), "original_hash": original.as_str() })
    );
    let earlier = SourceVersionId::from_uuid(uuid::Uuid::max());
    assert_eq!(
        full_copy_json(&FullCopyOutcome::KeptForNewVersion {
            version,
            original: original.clone(),
            earlier,
        }),
        json!({
            "made": true, "version": version.to_string(), "original_hash": original.as_str(),
            "earlier_version": earlier.to_string(),
        })
    );
    assert_eq!(
        full_copy_json(&FullCopyOutcome::NotMade {
            reason: "unreachable".into()
        }),
        json!({ "made": false, "reason": "unreachable" })
    );
}

#[test]
fn a_fetched_source_carries_its_fingerprint_and_retrieval_details() {
    let (mut conn, world) = (db(), World::new());
    let fetched = add_source(&mut conn, &world.env(), &Actor::User, &request()).unwrap();
    let shown = fetched_json(&fetched);
    assert_eq!(keys(&shown), set(&["source", "version", "extraction"]));
    assert_eq!(
        shown["source"],
        json!({
            "id": fetched.source.id.to_string(), "locator": LOCATOR, "type": "text_file",
            "new": true, "keep_full_copy": false,
        })
    );
    assert_eq!(
        keys(&shown["version"]),
        set(&[
            "id",
            "new",
            "original_hash",
            "byte_size",
            "content_type",
            "retrieved_at",
            "retrieved_from",
        ])
    );
    assert_eq!(
        shown["version"]["original_hash"],
        BlobId::of(SOURCE.as_bytes()).as_str()
    );
    assert_eq!(shown["version"]["retrieved_at"], START_TEXT);
    assert_eq!(keys(&shown["extraction"]), set(&["id", "text_hash"]));
}

#[test]
fn a_claim_carries_its_header_credibility_freshness_and_quotes() {
    let (mut conn, world) = (db(), World::new());
    let view = world.claim(&mut conn);
    let shown = claim_json(&view);
    assert_eq!(
        keys(&shown),
        set(&[
            "id",
            "page",
            "type",
            "class",
            "kind",
            "status",
            "recheck",
            "content",
            "frames",
            "credibility",
            "freshness",
            "warnings",
            "quotes",
        ])
    );
    assert_eq!(shown["id"], view.claim.id.to_string());
    assert_eq!(shown["page"]["title"], "Pendel");
    assert_eq!(shown["type"], "measured_value");
    assert!(shown["content"]["structured"].is_object());
    assert_eq!(
        keys(&shown["credibility"]),
        set(&["level", "independent_sources", "explanation"])
    );
    assert_eq!(shown["freshness"], freshness_json(&view.freshness));
    let origin = view.origins().next().unwrap();
    assert_eq!(shown["quotes"], json!([origin_json(origin)]));
}

#[test]
fn a_quote_origin_carries_its_evidence_fingerprints_and_recheck_state() {
    let (mut conn, world) = (db(), World::new());
    let view = world.claim(&mut conn);
    let origin = view.origins().next().unwrap();
    let shown = origin_json(origin);
    assert_eq!(
        keys(&shown),
        set(&[
            "id",
            "text",
            "language",
            "note",
            "excerpt",
            "page",
            "path",
            "lines",
            "source",
            "version",
            "extraction",
            "recheck",
            "verified",
            "verified_here",
            "removed_observations",
            "full_copy",
        ])
    );
    assert_eq!(shown["text"], QUOTE);
    assert_eq!(shown["note"], QUOTED_NOTE);
    assert_eq!(shown["source"]["rating"], "unrated");
    assert_eq!(shown["recheck"], recheck_text(&origin.recheck));
    assert_eq!(shown["verified"], true);
    assert_eq!(shown["full_copy"], Value::Null);

    let quote = quote_origin(&conn, &world.env(), &Actor::User, origin.quote.id).unwrap();
    assert_eq!(recheck_json(&quote), shown);
}

#[test]
fn a_kept_full_copy_names_the_source_the_outcome_and_where_the_copy_is() {
    let (mut conn, world) = (db(), World::new());
    let view = world.claim(&mut conn);
    let origin = view.origins().next().unwrap();
    let (source, quote) = (origin.source.id, origin.quote.id);
    let result = keep_full_copy(&mut conn, &world.env(), &Actor::User, source).unwrap();
    assert_eq!(
        keep_full_copy_json(&result),
        json!({
            "source": { "id": source.to_string(), "locator": LOCATOR, "keep_full_copy": true },
            "full_copy": full_copy_json(&result.outcome),
        })
    );
    assert_eq!(keep_full_copy_json(&result)["full_copy"]["made"], true);

    let QuoteView::Present(origin) =
        quote_origin(&conn, &world.env(), &Actor::User, quote).unwrap()
    else {
        panic!("the quote was removed");
    };
    let copy = &origin_json(&origin)["full_copy"];
    assert_eq!(keys(copy), set(&["hash", "held_here", "location"]));
    assert_eq!(copy["hash"], BlobId::of(SOURCE.as_bytes()).as_str());
    assert_eq!(copy["held_here"], true);
}
