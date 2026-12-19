//! Reading the wiki as the knowledge-base facade needs it: experts by name, pages with the links
//! that reach them, the claims of a page, a claim's frames, the claims that cite a quote, one
//! quote by id, and the replay data of a proposal (T058, T060, T061).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::claim::ClaimStatus;
use brain_core::ids::{QuoteId, SourceExtractionId};
use brain_core::intake::{Content, FrameBasis, FrameLink};
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Raw;
use brain_store::history_removal::{remove_permanently, OwnerRemoval, RemovalTarget};
use brain_store::wiki_repo::{self, NewExpert, NewPage, PageKind, QuoteRef};
use brain_store::StoreError;
use common::fixtures::*;
use common::DEVICE;
use rusqlite::Connection;

fn add_page(conn: &Connection, n: u128, title: &str, kind: PageKind) {
    wiki_repo::add_page(
        conn,
        &NewPage {
            id: page_id(n),
            wiki_id: uuid(2),
            title,
            kind,
        },
    )
    .unwrap();
}

#[test]
fn experts_are_listed_by_name_and_found_by_their_exact_name() {
    let (mut conn, _) = seeded();
    wiki_repo::create_expert_with_wiki(
        &mut conn,
        &NewExpert {
            expert_id: uuid(30),
            wiki_id: uuid(31),
            name: "Mathematik",
            domain_description: "Analysis",
        },
    )
    .unwrap();
    let experts = wiki_repo::experts(&mut Raw(&conn)).unwrap();
    let names: Vec<&str> = experts.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Mathematik", "Physik"]);
    let physics = wiki_repo::find_expert(&mut Raw(&conn), "Physik")
        .unwrap()
        .unwrap();
    assert_eq!((physics.id, physics.wiki_id), (uuid(1), uuid(2)));
    assert_eq!(
        wiki_repo::find_expert(&mut Raw(&conn), "physik").unwrap(),
        None
    );
}

#[test]
fn a_page_is_read_by_id_and_the_pages_of_a_wiki_come_in_title_order() {
    let (conn, _) = seeded();
    add_page(&conn, 210, "Arbeit", PageKind::Overview);
    let page = wiki_repo::page(&mut Raw(&conn), page_id(PAGE)).unwrap();
    assert_eq!(
        (page.wiki_id, page.title.as_str(), page.kind),
        (uuid(2), "Pendel", PageKind::Concept)
    );
    let titles: Vec<String> = wiki_repo::pages_of_wiki(&mut Raw(&conn), uuid(2))
        .unwrap()
        .into_iter()
        .map(|p| p.title)
        .collect();
    assert_eq!(titles, ["Arbeit", "Pendel", "SI-Einheiten"]);
    assert!(matches!(
        wiki_repo::page(&mut Raw(&conn), page_id(999)),
        Err(StoreError::NotFound { .. })
    ));
}

#[test]
fn links_from_other_pages_and_from_claims_reach_a_page() {
    let (mut conn, version) = seeded();
    add_page(&conn, 210, "Arbeit", PageKind::Overview);
    assert_eq!(
        wiki_repo::inbound_links(&mut Raw(&conn), page_id(FRAME)).unwrap(),
        0
    );
    wiki_repo::add_page_link(&conn, page_id(210), page_id(FRAME)).unwrap();
    assert_eq!(
        wiki_repo::inbound_links(&mut Raw(&conn), page_id(FRAME)).unwrap(),
        1
    );
    let draft = with_frame(draft(version, 1, Content::Structured(pendulum(0.5))));
    let proposal = integrated(version, draft, &[]);
    record(&mut conn, 7_000, &proposal).unwrap();
    assert_eq!(
        wiki_repo::inbound_links(&mut Raw(&conn), page_id(FRAME)).unwrap(),
        2
    );
    assert_eq!(
        wiki_repo::inbound_links(&mut Raw(&conn), page_id(PAGE)).unwrap(),
        0
    );
}

#[test]
fn the_claims_of_a_page_come_in_id_order_with_their_frames() {
    let (mut conn, version) = seeded();
    let second = add_structured_claim(&mut conn, version, 20, 0.5);
    let draft = with_frame(draft(version, 10, Content::Structured(pendulum_length())));
    let proposal = integrated(version, draft, &[]);
    record(&mut conn, 7_001, &proposal).unwrap();
    let claims = wiki_repo::claims_of_page(&mut Raw(&conn), page_id(PAGE)).unwrap();
    let ids: Vec<_> = claims.iter().map(|c| c.id).collect();
    assert_eq!(ids, [claim_id(10), second]);
    assert!(claims.iter().all(|c| c.status == ClaimStatus::Integrated));
    assert_eq!(
        wiki_repo::frames_of_claim(&mut Raw(&conn), claim_id(10)).unwrap(),
        [FrameLink {
            frame: page_id(FRAME),
            basis: FrameBasis::StatedBySource
        }]
    );
    assert!(wiki_repo::frames_of_claim(&mut Raw(&conn), second)
        .unwrap()
        .is_empty());
}

fn first_quote(conn: &Connection, claim: brain_core::ids::ClaimId) -> QuoteId {
    match &wiki_repo::quotes_of_claim(&mut Raw(conn), claim).unwrap()[0] {
        QuoteRef::Present(quote) => quote.id,
        QuoteRef::Removed(marker) => panic!("removed: {marker:?}"),
    }
}

#[test]
fn the_claims_citing_a_quote_are_listed_and_one_quote_is_read_by_id() {
    let (mut conn, version) = seeded();
    let mass = add_structured_claim(&mut conn, version, 1, 0.5);
    let draft = draft(version, 2, Content::Structured(pendulum_length()));
    let proposal = integrated(version, draft, &[]);
    record(&mut conn, 7_002, &proposal).unwrap();
    let quote = first_quote(&conn, mass);
    assert_eq!(
        wiki_repo::claims_citing_quote(&mut Raw(&conn), quote).unwrap(),
        [mass, claim_id(2)]
    );
    match wiki_repo::quote(&mut Raw(&conn), quote).unwrap() {
        QuoteRef::Present(stored) => assert_eq!(stored.text, QUOTE),
        QuoteRef::Removed(marker) => panic!("removed: {marker:?}"),
    }
    let unknown = QuoteId::from_uuid(uuid(4_242));
    assert!(matches!(
        wiki_repo::quote(&mut Raw(&conn), unknown),
        Err(StoreError::NotFound { .. })
    ));
}

#[test]
fn a_removed_quote_reads_as_removed() {
    let (mut conn, version) = seeded();
    let claim = add_structured_claim(&mut conn, version, 1, 0.5);
    let quote = first_quote(&conn, claim);
    remove_permanently(
        &mut conn,
        &MemoryBlobs::new(),
        DEVICE,
        &OwnerRemoval {
            actor: &Actor::User,
            reason: "Testfall",
            at: now(),
        },
        RemovalTarget::SourceVersion(version),
    )
    .unwrap();
    assert!(matches!(
        wiki_repo::quote(&mut Raw(&conn), quote).unwrap(),
        QuoteRef::Removed(_)
    ));
}

fn check_results(conn: &Connection, proposal: u128) -> serde_json::Value {
    let text: String = conn
        .query_row(
            "SELECT check_results FROM proposal WHERE id = ?1",
            [uuid(proposal).to_string()],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn record_with_extractions(
    conn: &mut Connection,
    n: u128,
    proposal: &brain_core::intake::Proposal,
    extractions: &[SourceExtractionId],
) {
    let evidence = evidence(proposal);
    wiki_repo::record_decision(
        conn,
        units(),
        &wiki_repo::IntakeRecord {
            proposal_id: uuid(n),
            revision_id: uuid(n + 1_000),
            proposal,
            evidence: &evidence,
            extractions,
            at: now(),
        },
    )
    .unwrap();
}

#[test]
fn a_proposal_keeps_the_extractions_it_was_checked_against_and_its_verified_quotes() {
    let (mut conn, version) = seeded();
    let extraction = add_extraction(&conn, version, SOURCE_TEXT);
    let proposal = integrated(
        version,
        draft(version, 1, Content::Structured(pendulum(0.5))),
        &[],
    );
    record_with_extractions(&mut conn, 7_003, &proposal, &[extraction]);
    let results = check_results(&conn, 7_003);
    assert_eq!(results["extractions"], serde_json::json!([extraction]));
    let quote = &proposal.checked().unwrap().quotes[0];
    let recorded = &results["quotes"][0];
    assert_eq!(recorded["quote_id"], serde_json::json!(quote.id));
    assert_eq!(recorded["source_version"], serde_json::json!(version));
    assert_eq!(recorded["extraction_id"], serde_json::json!(extraction));
    assert_eq!(recorded["outcome"], "verified");
    let span = quote.verified.normalized_span();
    assert_eq!(recorded["normalized_start"], span.start());
    assert_eq!(recorded["normalized_end"], span.end());
    assert_eq!(
        recorded["verifier_version"],
        quote.verified.verifier_version()
    );
    let mut rejected_draft = draft(version, 2, Content::Structured(pendulum(0.6)));
    rejected_draft.actor = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    let rejected = check(version, rejected_draft, &[]);
    assert_eq!(rejected.stage(), brain_core::intake::Stage::Rejected);
    record_with_extractions(&mut conn, 7_005, &rejected, &[extraction]);
    let results = check_results(&conn, 7_005);
    let rejected_quote = &rejected.checks().verified_quotes[0];
    assert_eq!(
        results["quotes"][0]["quote_id"],
        serde_json::json!(rejected_quote.id)
    );
    assert_eq!(
        results["quotes"][0]["source_version"],
        serde_json::json!(version)
    );
    assert_eq!(
        results["quotes"][0]["extraction_id"],
        serde_json::json!(extraction)
    );
    assert_eq!(
        results["quotes"][0]["verifier_version"],
        serde_json::json!(rejected_quote.verified.verifier_version())
    );
}

#[test]
fn a_rejected_proposal_keeps_its_extractions_and_no_verified_quote() {
    let (mut conn, version) = seeded();
    let extraction = add_extraction(&conn, version, SOURCE_TEXT);
    let mut altered = draft(version, 1, Content::Structured(pendulum(0.5)));
    altered.quotes[0].text = QUOTE.replace("Pendel", "Uhrwerk");
    altered.actor = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    let proposal = check(version, altered, &[]);
    record_with_extractions(&mut conn, 7_004, &proposal, &[extraction]);
    let results = check_results(&conn, 7_004);
    assert_eq!(results["extractions"], serde_json::json!([extraction]));
    assert_eq!(results["quotes"], serde_json::json!([]));
    assert_eq!(results["quote"], "failed");
}
