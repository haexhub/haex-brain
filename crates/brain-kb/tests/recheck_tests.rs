//! Re-check by re-fetch (T063i, FR-097, FR-098, SC-040): an unchanged source is verified again
//! as the same version, a changed one gives a new version and marks its claims, an unreachable
//! one keeps its last success unless a matching full copy is readable on this device. Excerpts
//! are never touched.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::error::PortError;
use brain_core::ids::{ClaimId, QuoteId};
use brain_core::ports::BlobPort;
use brain_core::ports_fakes::{FakePermit, MemoryBlobs};
use brain_core::recheck::{RecheckDecision, RecheckState, VerifiedBy};
use brain_kb::propose::propose;
use brain_kb::read::where_from;
use brain_kb::recheck::{recheck_quote, Revalidation};
use brain_kb::view::QuoteOrigin;
use brain_kb::{Env, KbError};
use brain_store::source_repo::{self, NewFullCopy, StoredBlob};
use brain_store::wiki_repo::{self, QuoteRef, StoredQuote};
use brain_store::StoreError;
use common::*;
use rusqlite::Connection;

const CHANGED: &str = "Vorwort.\n\nEin mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.\n\nAnhang.";

/// The pendulum claim, a day later; returns the claim and its quote.
fn claim_and_quote(conn: &mut Connection, world: &World) -> (ClaimId, QuoteId) {
    let page = seed(conn);
    let claim = integrate(conn, world, pendulum(page));
    world.advance_days(1);
    (claim, origin(conn, world, claim).quote.id)
}

fn origin(conn: &Connection, world: &World, claim: ClaimId) -> QuoteOrigin {
    origin_on(conn, &world.env(), claim)
}

fn origin_on(conn: &Connection, env: &Env<'_>, claim: ClaimId) -> QuoteOrigin {
    let view = where_from(conn, env, &Actor::User, claim).unwrap();
    let origins: Vec<QuoteOrigin> = view.origins().cloned().collect();
    assert_eq!(origins.len(), 1);
    origins.into_iter().next().unwrap()
}

fn stored(conn: &Connection, quote: QuoteId) -> StoredQuote {
    match wiki_repo::quote(conn, quote).unwrap() {
        QuoteRef::Present(quote) => *quote,
        QuoteRef::Removed(marker) => panic!("removed: {marker:?}"),
    }
}

fn decision(conn: &mut Connection, env: &Env<'_>, quote: QuoteId) -> RecheckDecision {
    match recheck_quote(conn, env, &Actor::User, quote).unwrap() {
        Revalidation::Checked(decisions) => {
            assert_eq!(decisions.len(), 1);
            decisions.into_iter().next().unwrap()
        }
        other => panic!("not checked: {other:?}"),
    }
}

fn unreachable(world: &World) {
    world.fetch.fail(
        LOCATOR,
        PortError::NotFound {
            port: "FetchPort",
            what: LOCATOR.into(),
        },
    );
}

/// Records a full copy of the claim's version with `blobs` holding its bytes or not.
fn full_copy_row(conn: &Connection, world: &World, claim: ClaimId) {
    let origin = origin(conn, world, claim);
    source_repo::set_keep_full_copy(conn, origin.source.id, true).unwrap();
    source_repo::add_full_copy(
        conn,
        &NewFullCopy {
            source_version: origin.version.id,
            original: &StoredBlob {
                hash: origin.version.archive_hash.clone(),
                size: SOURCE_TEXT.len() as u64,
            },
            texts: &[],
            requested_at: world.clock_now(),
            made_on_device: DEVICE,
        },
    )
    .unwrap();
}

#[test]
fn an_unchanged_source_is_verified_again_as_the_same_version() {
    let (mut conn, world) = (db(), World::new());
    let (claim, quote) = claim_and_quote(&mut conn, &world);
    let decision = decision(&mut conn, &world.env(), quote);
    assert!(matches!(
        decision,
        RecheckDecision::Verified {
            new_extraction: false,
            ..
        }
    ));
    assert_eq!(count(&conn, "SELECT count(*) FROM source_version"), 1);
    assert_eq!(count(&conn, "SELECT count(*) FROM quote_check"), 1);
    let origin = origin(&conn, &world, claim);
    assert!(matches!(
        &origin.recheck,
        RecheckState::Verified(last) if last.by == VerifiedBy::Refetch && last.at == world.clock_now()
    ));
    assert!(!wiki_repo::claim(&conn, claim).unwrap().recheck);
}

#[test]
fn a_changed_source_gives_a_new_version_marks_the_claim_and_keeps_excerpt_and_fingerprint() {
    let (mut conn, world) = (db(), World::new());
    let (claim, quote) = claim_and_quote(&mut conn, &world);
    let before = origin(&conn, &world, claim);
    world.serve(LOCATOR, CHANGED);
    let decision = decision(&mut conn, &world.env(), quote);
    assert!(matches!(decision, RecheckDecision::SourceChanged { .. }));
    assert_eq!(count(&conn, "SELECT count(*) FROM source_version"), 2);
    assert!(wiki_repo::claim(&conn, claim).unwrap().recheck);
    let after = origin(&conn, &world, claim);
    assert_eq!(after.quote, before.quote, "quote and excerpt untouched");
    assert_eq!(
        after.version, before.version,
        "the first version keeps its fingerprint"
    );
    assert!(matches!(after.recheck, RecheckState::ToBeRechecked { .. }));
}

#[test]
fn rechecking_one_quote_marks_claims_citing_other_quotes_from_the_same_old_version() {
    let (mut conn, world) = (db(), World::new());
    let (first_claim, first_quote) = claim_and_quote(&mut conn, &world);
    let mut second_input = pendulum(seed_page(&conn));
    second_input.content = brain_core::intake::Content::Structured(length());
    second_input.quotes[0].text = "Ein mathematisches Pendel mit der Länge l = 1,00 m".into();
    let second_claim = integrate(&mut conn, &world, second_input);
    let second_quote = origin(&conn, &world, second_claim).quote.id;
    assert_ne!(first_quote, second_quote);

    world.serve(LOCATOR, CHANGED);
    let decision = decision(&mut conn, &world.env(), first_quote);

    assert!(matches!(decision, RecheckDecision::SourceChanged { .. }));
    assert!(wiki_repo::claim(&conn, first_claim).unwrap().recheck);
    assert!(wiki_repo::claim(&conn, second_claim).unwrap().recheck);
}

#[test]
fn an_empty_pdf_refetch_records_a_changed_version_and_marks_its_claim() {
    use brain_core::ports::PdfText;
    use brain_kb::sources::SourceRequest;
    use brain_store::source_repo::SourceType;

    const PDF: &str = "https://example.org/pendel.pdf";
    let (mut conn, world) = (db(), World::new());
    world.permit.allow(PDF);
    let original = b"%PDF original";
    world.serve(PDF, std::str::from_utf8(original).unwrap());
    world.pdf.respond(
        original,
        PdfText {
            text: SOURCE_TEXT.into(),
            extractor_version: "test-pdf".into(),
            page_starts: None,
        },
    );
    let mut input = pendulum(seed(&mut conn));
    input.quotes[0].source = SourceRequest {
        locator: PDF.into(),
        ty: SourceType::Pdf,
        file: None,
    };
    let claim = integrate(&mut conn, &world, input);
    let quote = origin(&conn, &world, claim).quote.id;

    let changed = b"%PDF changed";
    world.serve(PDF, std::str::from_utf8(changed).unwrap());
    world.pdf.respond(
        changed,
        PdfText {
            text: " \n -- ".into(),
            extractor_version: "test-pdf".into(),
            page_starts: None,
        },
    );
    let decision = decision(&mut conn, &world.env(), quote);

    assert!(matches!(decision, RecheckDecision::SourceChanged { .. }));
    assert!(wiki_repo::claim(&conn, claim).unwrap().recheck);
    assert_eq!(count(&conn, "SELECT count(*) FROM source_version"), 2);
}

#[test]
fn an_empty_pdf_refetch_of_unchanged_bytes_records_the_quote_as_missing() {
    use brain_core::ports::PdfText;
    use brain_kb::sources::SourceRequest;
    use brain_store::source_repo::SourceType;

    const PDF: &str = "https://example.org/unchanged-pendel.pdf";
    let (mut conn, world) = (db(), World::new());
    world.permit.allow(PDF);
    let original = b"%PDF original";
    world.serve(PDF, std::str::from_utf8(original).unwrap());
    world.pdf.respond(
        original,
        PdfText {
            text: SOURCE_TEXT.into(),
            extractor_version: "test-pdf".into(),
            page_starts: None,
        },
    );
    let mut input = pendulum(seed(&mut conn));
    input.quotes[0].source = SourceRequest {
        locator: PDF.into(),
        ty: SourceType::Pdf,
        file: None,
    };
    let claim = integrate(&mut conn, &world, input);
    let quote = origin(&conn, &world, claim).quote.id;

    world.pdf.respond(
        original,
        PdfText {
            text: " \n -- ".into(),
            extractor_version: "test-pdf".into(),
            page_starts: None,
        },
    );
    let decision = decision(&mut conn, &world.env(), quote);

    assert!(matches!(decision, RecheckDecision::QuoteMissing { .. }));
    assert!(wiki_repo::claim(&conn, claim).unwrap().recheck);
    assert_eq!(count(&conn, "SELECT count(*) FROM source_version"), 1);
}

#[test]
fn an_unreachable_source_shows_its_last_success_and_is_not_verified() {
    let (mut conn, world) = (db(), World::new());
    let (claim, quote) = claim_and_quote(&mut conn, &world);
    unreachable(&world);
    let decision = decision(&mut conn, &world.env(), quote);
    assert!(matches!(decision, RecheckDecision::Unreachable { .. }));
    let origin = origin(&conn, &world, claim);
    match &origin.recheck {
        RecheckState::Unreachable {
            last_success,
            attempted_at,
        } => {
            assert_eq!(last_success.by, VerifiedBy::Intake);
            assert_eq!(last_success.archive_hash, origin.version.archive_hash);
            assert_eq!(*attempted_at, world.clock_now());
        }
        other => panic!("expected unreachable, got {other:?}"),
    }
    assert!(!origin.recheck.is_verified() && !origin.verified_here);
    assert_eq!(origin.quote.excerpt.text, PARAGRAPH);
}

#[test]
fn an_unreachable_source_is_verified_against_a_matching_full_copy_readable_here() {
    let (mut conn, world) = (db(), World::new());
    let (claim, quote) = claim_and_quote(&mut conn, &world);
    full_copy_row(&conn, &world, claim);
    world.blobs.put(SOURCE_TEXT.as_bytes()).unwrap();
    unreachable(&world);
    let decision = decision(&mut conn, &world.env(), quote);
    assert!(
        matches!(decision, RecheckDecision::VerifiedAgainstFullCopy { .. }),
        "{decision:?}"
    );
    let origin = origin(&conn, &world, claim);
    assert!(matches!(
        &origin.recheck,
        RecheckState::Verified(last) if last.by == VerifiedBy::FullCopy
    ));
}

#[test]
fn a_synchronised_full_copy_row_without_bytes_here_leaves_the_source_unreachable() {
    let (mut conn, world) = (db(), World::new());
    let (claim, quote) = claim_and_quote(&mut conn, &world);
    full_copy_row(&conn, &world, claim);
    world.blobs.put(SOURCE_TEXT.as_bytes()).unwrap();
    unreachable(&world);
    // The other device received the rows by synchronisation, but not the file.
    let empty = MemoryBlobs::new();
    let other = Env {
        blobs: &empty,
        ..world.env_on(OTHER_DEVICE)
    };
    let decision = decision(&mut conn, &other, quote);
    assert!(
        matches!(decision, RecheckDecision::Unreachable { .. }),
        "{decision:?}"
    );
    let origin = origin_on(&conn, &other, claim);
    assert!(matches!(origin.recheck, RecheckState::Unreachable { .. }));
}

#[test]
fn a_full_copy_text_that_is_not_the_recorded_extraction_does_not_stand_in() {
    let (mut conn, world) = (db(), World::new());
    let (claim, quote) = claim_and_quote(&mut conn, &world);
    let origin = origin(&conn, &world, claim);
    source_repo::set_keep_full_copy(&conn, origin.source.id, true).unwrap();
    let wrong = world.blobs.put(QUOTE.as_bytes()).unwrap();
    world.blobs.put(SOURCE_TEXT.as_bytes()).unwrap();
    source_repo::add_full_copy(
        &conn,
        &NewFullCopy {
            source_version: origin.version.id,
            original: &StoredBlob {
                hash: origin.version.archive_hash.clone(),
                size: SOURCE_TEXT.len() as u64,
            },
            texts: &[(
                origin.extraction.id,
                StoredBlob {
                    hash: wrong,
                    size: QUOTE.len() as u64,
                },
            )],
            requested_at: world.clock_now(),
            made_on_device: DEVICE,
        },
    )
    .unwrap();
    unreachable(&world);
    let decision = decision(&mut conn, &world.env(), quote);
    assert!(
        matches!(decision, RecheckDecision::Unreachable { .. }),
        "{decision:?}"
    );
}

#[test]
fn a_failing_fetch_leaves_quote_and_excerpt_untouched() {
    let (mut conn, world) = (db(), World::new());
    let (_, quote) = claim_and_quote(&mut conn, &world);
    let before = stored(&conn, quote);
    world.fetch.fail(
        LOCATOR,
        PortError::Failed {
            port: "FetchPort",
            detail: "connection reset".into(),
        },
    );
    decision(&mut conn, &world.env(), quote);
    assert_eq!(stored(&conn, quote), before);
    assert_eq!(count(&conn, "SELECT count(*) FROM source_version"), 1);
}

#[test]
fn a_source_that_is_not_permitted_is_not_fetched_and_nothing_is_recorded() {
    let (mut conn, world) = (db(), World::new());
    let (_, quote) = claim_and_quote(&mut conn, &world);
    let fetches = world.fetch.calls().len();
    let nothing = FakePermit::new();
    let env = Env {
        permit: &nothing,
        ..world.env()
    };
    let outcome = recheck_quote(&mut conn, &env, &Actor::User, quote).unwrap();
    assert!(matches!(outcome, Revalidation::NotPermitted { .. }));
    assert_eq!(world.fetch.calls().len(), fetches);
    assert_eq!(count(&conn, "SELECT count(*) FROM quote_check"), 0);
}

#[test]
fn an_unknown_quote_is_not_found() {
    let (mut conn, world) = (db(), World::new());
    let unknown = QuoteId::from_uuid(uuid::Uuid::from_u128(1));
    let error = recheck_quote(&mut conn, &world.env(), &Actor::User, unknown).unwrap_err();
    assert!(matches!(error, KbError::Store(StoreError::NotFound { .. })));
}

#[test]
fn an_agent_without_the_read_level_may_not_recheck() {
    let (mut conn, world) = (db(), World::new());
    let (_, quote) = claim_and_quote(&mut conn, &world);
    let off = Actor::agent("helfer", AccessLevel::Off).unwrap();
    let error = recheck_quote(&mut conn, &world.env(), &off, quote).unwrap_err();
    assert!(matches!(error, KbError::NotAllowed { .. }), "{error:?}");
}

#[test]
fn a_new_version_gets_a_full_copy_only_while_the_source_keeps_one() {
    let (mut conn, world) = (db(), World::new());
    let (claim, quote) = claim_and_quote(&mut conn, &world);
    world.serve(LOCATOR, CHANGED);
    decision(&mut conn, &world.env(), quote);
    assert_eq!(world.blobs.writes(), 0, "no full copy without the request");
    assert_eq!(count(&conn, "SELECT count(*) FROM full_copy"), 0);

    let source = origin(&conn, &world, claim).source.id;
    source_repo::set_keep_full_copy(&conn, source, true).unwrap();
    world.serve(LOCATOR, &CHANGED.replace("Anhang.", "Register."));
    decision(&mut conn, &world.env(), quote);
    assert_eq!(count(&conn, "SELECT count(*) FROM full_copy"), 1);
    assert_eq!(world.blobs.len(), 1, "the text equals the original bytes");
    let copied: String = conn
        .query_row("SELECT original_blob FROM full_copy", [], |row| row.get(0))
        .unwrap();
    assert!(source_repo::blob_location(
        &conn,
        DEVICE,
        &brain_core::ids::BlobId::of(CHANGED.replace("Anhang.", "Register.").as_bytes())
    )
    .unwrap()
    .is_some_and(|location| location.present));
    assert_eq!(
        copied,
        brain_core::ids::BlobId::of(CHANGED.replace("Anhang.", "Register.").as_bytes()).as_str()
    );
}

#[test]
fn a_full_copy_of_a_later_version_does_not_stand_in_for_the_quotes_version() {
    let (mut conn, world) = (db(), World::new());
    let (claim, quote) = claim_and_quote(&mut conn, &world);
    let source = origin(&conn, &world, claim).source.id;
    source_repo::set_keep_full_copy(&conn, source, true).unwrap();
    world.serve(LOCATOR, CHANGED);
    decision(&mut conn, &world.env(), quote);
    assert_eq!(
        count(&conn, "SELECT count(*) FROM full_copy"),
        1,
        "of the new version"
    );
    world.advance_days(1);
    unreachable(&world);
    let decision = decision(&mut conn, &world.env(), quote);
    assert!(
        matches!(decision, RecheckDecision::Unreachable { .. }),
        "{decision:?}"
    );
}

// ---- a new claim from a source already known (FR-097) ----

#[test]
fn a_new_claim_from_a_known_source_rechecks_the_quotes_resting_on_it() {
    let (mut conn, world) = (db(), World::new());
    let (claim, _) = claim_and_quote(&mut conn, &world);
    let mut input = pendulum(seed_page(&conn));
    input.content = brain_core::intake::Content::Structured(length());
    let outcome = propose(&mut conn, &world.env(), &Actor::User, input).unwrap();
    assert_eq!(world.fetch.calls().len(), 2, "one fetch serves both");
    assert_ne!(new_claim(&outcome), claim);
    assert_eq!(count(&conn, "SELECT count(*) FROM quote_check"), 1);
    assert!(matches!(
        &origin(&conn, &world, claim).recheck,
        RecheckState::Verified(last) if last.by == VerifiedBy::Refetch
    ));
}

#[test]
fn a_new_claim_from_a_changed_known_source_marks_the_claims_on_the_old_version() {
    let (mut conn, world) = (db(), World::new());
    let (claim, _) = claim_and_quote(&mut conn, &world);
    world.serve(LOCATOR, CHANGED);
    let mut input = pendulum(seed_page(&conn));
    input.content = brain_core::intake::Content::Structured(length());
    propose(&mut conn, &world.env(), &Actor::User, input).unwrap();
    assert!(wiki_repo::claim(&conn, claim).unwrap().recheck);
    assert!(matches!(
        origin(&conn, &world, claim).recheck,
        RecheckState::ToBeRechecked { .. }
    ));
    assert_eq!(origin(&conn, &world, claim).quote.excerpt.text, PARAGRAPH);
}

/// The page "Pendel" that `seed` created.
fn seed_page(conn: &Connection) -> brain_core::ids::PageId {
    let id: String = conn
        .query_row("SELECT id FROM page WHERE title = 'Pendel'", [], |row| {
            row.get(0)
        })
        .unwrap();
    brain_core::ids::PageId::from_uuid(id.parse().unwrap())
}

/// The pendulum's length, a claim distinct from its mass.
fn length() -> brain_core::claim::StructuredValue {
    brain_core::claim::StructuredValue::new(
        brain_core::claim::Atom::Surface("Pendel".into()),
        Some(brain_core::claim::Atom::Surface("Länge".into())),
        brain_core::claim::Value::Measure(brain_core::claim::Measure {
            value: 1.0,
            unit: "m".into(),
            uncertainty: None,
        }),
    )
}
