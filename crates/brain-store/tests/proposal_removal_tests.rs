//! Review regression for permanent removal (FR-061, SC-006): the copies of removed content that
//! intake proposals keep in their draft go with it, while the proposals themselves stay.

mod common;

use brain_core::actor::Actor;
use brain_core::intake::{Content, Stage};
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Raw;
use brain_store::history_removal::{remove_permanently, OwnerRemoval, RemovalTarget};
use brain_store::wiki_repo::{self, Author, NewRevision};
use common::fixtures::*;
use common::{count, DEVICE};
use rusqlite::Connection;
use uuid::Uuid;

/// Words that only the quote of the source text and the drafts built from it contain.
const COPY: &str = "Schwerefeld";

fn owner() -> OwnerRemoval<'static> {
    OwnerRemoval {
        actor: &Actor::User,
        reason: "wrong book",
        at: at(9_000_000),
    }
}

fn remove(conn: &mut Connection, target: RemovalTarget) {
    remove_permanently(conn, &MemoryBlobs::new(), DEVICE, &owner(), target).unwrap();
}

/// Everything a proposal row keeps besides its identity and stage.
fn payload(conn: &Connection, proposal: Uuid) -> String {
    conn.query_row(
        "SELECT claim_draft || check_results || coalesce(rejection_reason, '') || source_ref
         FROM proposal WHERE id = ?1",
        [proposal.to_string()],
        |row| row.get(0),
    )
    .unwrap()
}

fn identity(conn: &Connection, proposal: Uuid) -> (String, String, Option<String>, String) {
    conn.query_row(
        "SELECT actor_kind, stage, claim_id, proposed_at FROM proposal WHERE id = ?1",
        [proposal.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
    .unwrap()
}

#[test]
fn removing_a_source_version_removes_the_quotes_its_proposals_still_hold() {
    let (mut conn, version) = seeded();
    let other_source = add_source(&conn, 11, "file:other.txt");
    // Intake checks every quote against `SOURCE_TEXT`, so the other version holds it too.
    let other_version = add_version(&conn, other_source, SOURCE_TEXT.as_bytes());
    // An integrated proposal, one that only waits as checked, and one of another version.
    add_structured_claim(&mut conn, version, 100, 0.5);
    let waiting = check(
        version,
        draft(version, 101, Content::Structured(pendulum_length())),
        &[],
    );
    assert_eq!(waiting.stage(), Stage::Checked);
    record(&mut conn, 2, &waiting).unwrap();
    add_structured_claim(&mut conn, other_version, 102, 0.5);
    let (integrated, waiting, elsewhere) = (uuid(5_100), uuid(2), uuid(5_102));
    for proposal in [integrated, waiting, elsewhere] {
        assert!(payload(&conn, proposal).contains(COPY), "precondition");
    }
    let before = (identity(&conn, integrated), identity(&conn, waiting));

    remove(&mut conn, RemovalTarget::SourceVersion(version));

    for proposal in [integrated, waiting] {
        assert!(
            !payload(&conn, proposal).contains(COPY),
            "a copy of the removed quote is left in proposal {proposal}"
        );
    }
    assert!(
        payload(&conn, elsewhere).contains(COPY),
        "a proposal that cites another version keeps its draft"
    );
    assert_eq!(
        before,
        (identity(&conn, integrated), identity(&conn, waiting)),
        "the proposals keep their identity, stage and claim"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM proposal_payload_removal", &[]),
        2,
        "each scrubbed proposal refers to the removal that scrubbed it"
    );
}

#[test]
fn removing_the_first_revision_of_a_claim_removes_its_content_from_the_creating_proposal() {
    let (mut conn, version) = seeded();
    let claim = add_structured_claim(&mut conn, version, 100, 0.5);
    add_structured_claim(&mut conn, version, 101, 0.5);
    let first = wiki_repo::current_revision(&mut Raw(&conn), claim)
        .unwrap()
        .unwrap();
    let content = Content::Structured(pendulum(0.6));
    wiki_repo::append_revision(
        &conn,
        units(),
        &NewRevision {
            id: uuid(9_000),
            claim_id: claim,
            parent: Some(first.id),
            content: &content,
            author: Author::Code {
                rule: "edit".into(),
            },
            reason: "edit",
            at: at(2_000_000),
        },
    )
    .unwrap();
    let (creating, unrelated) = (uuid(5_100), uuid(5_101));
    assert!(payload(&conn, creating).contains("0.5"), "precondition");
    let before = identity(&conn, creating);

    remove(&mut conn, RemovalTarget::ClaimRevision(first.id));

    let left = payload(&conn, creating);
    assert!(
        !left.contains("0.5") && !left.contains(COPY),
        "the original content is left in the proposal: {left}"
    );
    assert_eq!(identity(&conn, creating), before);
    assert!(
        payload(&conn, unrelated).contains("0.5"),
        "the proposal of another claim is untouched"
    );
}
