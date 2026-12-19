//! Routine upkeep through the facade (T033, FR-048, FR-050): after every intake and on demand, the
//! maintenance decisions are made over the stored wiki without a question to the user, and nothing
//! is deleted.

mod common;

use brain_core::actor::Actor;
use brain_core::claim::StructuredValue;
use brain_core::ids::ClaimId;
use brain_core::intake::Content;
use brain_core::maintenance::{Decision, Finding, Subject, VisibleState};
use brain_kb::pages::add_page;
use brain_kb::upkeep::run;
use brain_store::db::Raw;
use brain_store::history_removal::{remove_permanently, OwnerRemoval, RemovalTarget};
use brain_store::wiki_repo::{self, append_revision, current_revision, Author, NewRevision};
use brain_store::wiki_repo::{PageKind, QuoteRef};
use common::*;
use rusqlite::Connection;
use uuid::Uuid;

fn findings_of(decisions: &[Decision], subject: Subject) -> Vec<Finding> {
    decisions
        .iter()
        .filter(|decision| decision.subject == subject)
        .map(|decision| decision.finding)
        .collect()
}

fn has_expired(decisions: &[Decision], claim: ClaimId) -> bool {
    findings_of(decisions, Subject::Claim(claim))
        .iter()
        .any(|finding| matches!(finding, Finding::Expired { .. }))
}

/// Changes the claim's content by a new revision of the user.
fn revise(conn: &Connection, world: &World, claim: ClaimId, value: StructuredValue) {
    let parent = current_revision(&mut Raw(conn), claim).unwrap().unwrap().id;
    append_revision(
        conn,
        vocabulary().units(),
        &NewRevision {
            id: Uuid::new_v4(),
            claim_id: claim,
            parent: Some(parent),
            content: &Content::Structured(value),
            author: Author::User,
            reason: "Korrektur",
            at: world.clock_now(),
        },
    )
    .unwrap();
}

#[test]
fn an_expired_claim_is_marked_to_be_rechecked_and_stays() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    let claim = integrate(&mut conn, &world, pendulum(page));
    assert!(!has_expired(&run(&mut conn, &world.env()).unwrap(), claim));
    world.advance_days(731);
    let decisions = run(&mut conn, &world.env()).unwrap();
    assert!(has_expired(&decisions, claim));
    assert!(decisions.iter().any(|decision| {
        decision.subject == Subject::Claim(claim) && decision.state == VisibleState::Recheck
    }));
    let stored = wiki_repo::claim(&mut Raw(&conn), claim).unwrap();
    assert!(stored.recheck);
    assert_eq!(count(&conn, "SELECT COUNT(*) FROM claim"), 1);
}

#[test]
fn a_second_run_does_not_report_a_marked_claim_as_expired_again() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    let claim = integrate(&mut conn, &world, pendulum(page));
    world.advance_days(731);
    assert!(has_expired(&run(&mut conn, &world.env()).unwrap(), claim));
    assert!(!has_expired(&run(&mut conn, &world.env()).unwrap(), claim));
    assert!(wiki_repo::claim(&mut Raw(&conn), claim).unwrap().recheck);
}

#[test]
fn a_new_proposal_runs_upkeep_and_marks_an_older_expired_claim() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    let old = integrate(&mut conn, &world, pendulum(page));
    world.advance_days(731);
    integrate(&mut conn, &world, cart(&world, page));
    assert!(wiki_repo::claim(&mut Raw(&conn), old).unwrap().recheck);
}

#[test]
fn an_unlinked_concept_page_is_flagged_and_an_overview_is_not() {
    let (mut conn, world) = (db(), World::new());
    let concept = seed(&mut conn);
    let overview = add_page(
        &mut conn,
        &Actor::User,
        "Physik",
        "Übersicht",
        PageKind::Overview,
    )
    .unwrap()
    .id;
    let decisions = run(&mut conn, &world.env()).unwrap();
    assert_eq!(
        findings_of(&decisions, Subject::Page(concept)),
        vec![Finding::UnlinkedPage]
    );
    assert!(findings_of(&decisions, Subject::Page(overview)).is_empty());

    wiki_repo::add_page_link(&conn, overview, concept).unwrap();
    let decisions = run(&mut conn, &world.env()).unwrap();
    assert!(findings_of(&decisions, Subject::Page(concept)).is_empty());
}

#[test]
fn a_claim_whose_only_source_version_was_removed_is_without_support_and_stays() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    let claim = integrate(&mut conn, &world, pendulum(page));
    assert!(!findings_of(
        &run(&mut conn, &world.env()).unwrap(),
        Subject::Claim(claim)
    )
    .contains(&Finding::Unsupported));
    let version = match &wiki_repo::quotes_of_claim(&mut Raw(&conn), claim).unwrap()[..] {
        [QuoteRef::Present(quote)] => quote.source_version,
        other => panic!("one present quote expected: {other:?}"),
    };
    remove_permanently(
        &mut conn,
        &world.blobs,
        DEVICE,
        &OwnerRemoval {
            actor: &Actor::User,
            reason: "Testfall",
            at: world.clock_now(),
        },
        RemovalTarget::SourceVersion(version),
    )
    .unwrap();
    let decisions = run(&mut conn, &world.env()).unwrap();
    assert!(findings_of(&decisions, Subject::Claim(claim)).contains(&Finding::Unsupported));
    assert_eq!(count(&conn, "SELECT COUNT(*) FROM claim"), 1);
}

#[test]
fn a_claim_revised_into_a_repeat_is_shown_as_a_duplicate_of_the_older_one() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    let older = integrate(&mut conn, &world, pendulum(page));
    world.advance_days(1);
    let newer = integrate(&mut conn, &world, cart(&world, page));
    assert!(findings_of(
        &run(&mut conn, &world.env()).unwrap(),
        Subject::Claim(newer)
    )
    .is_empty());

    revise(&conn, &world, newer, mass(0.5));
    let decisions = run(&mut conn, &world.env()).unwrap();
    assert_eq!(
        findings_of(&decisions, Subject::Claim(newer)),
        vec![Finding::Duplicate { of: older }]
    );
    assert!(findings_of(&decisions, Subject::Claim(older)).is_empty());
    assert_eq!(count(&conn, "SELECT COUNT(*) FROM claim"), 2);
}

#[test]
fn equal_claims_in_two_wikis_are_no_duplicates() {
    let (mut conn, world) = (db(), World::new());
    let physics = seed(&mut conn);
    let mechanics = add_page(
        &mut conn,
        &Actor::User,
        "Mechanik",
        "Pendel",
        PageKind::Concept,
    )
    .unwrap()
    .id;
    let first = integrate(&mut conn, &world, pendulum(physics));
    let second = integrate(&mut conn, &world, pendulum(mechanics));
    let decisions = run(&mut conn, &world.env()).unwrap();
    for claim in [first, second] {
        assert!(findings_of(&decisions, Subject::Claim(claim)).is_empty());
    }
}

#[test]
fn every_decision_carries_a_visible_label_and_nothing_is_deleted() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    integrate(&mut conn, &world, pendulum(page));
    world.advance_days(731);
    let tables = ["claim", "claim_revision", "page", "quote", "source_version"];
    let before: Vec<i64> = tables
        .iter()
        .map(|table| count(&conn, &format!("SELECT COUNT(*) FROM {table}")))
        .collect();
    let decisions = run(&mut conn, &world.env()).unwrap();
    assert!(decisions.len() >= 2, "{decisions:?}");
    assert!(decisions
        .iter()
        .all(|decision| !decision.state.label().is_empty()));
    let after: Vec<i64> = tables
        .iter()
        .map(|table| count(&conn, &format!("SELECT COUNT(*) FROM {table}")))
        .collect();
    assert_eq!(before, after);
}
