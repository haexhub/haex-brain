//! Review regressions for recording intake decisions: a release only applies to the content that
//! was checked (FR-058), and a proposal id belongs to one proposal (FR-005).

mod common;

use brain_core::actor::Actor;
use brain_core::claim::{ClaimKind, ClaimType, FactRelease};
use brain_core::ids::{ClaimId, ModelIdentityId};
use brain_core::intake::{Content, Disposition, Proposal, Stage};
use brain_store::db::Raw;
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::{count, rows};
use rusqlite::Connection;

const POSITION: &str = "Das Pendel wird ausgelenkt.";

/// A position about the pendulum that the checks matched, after which the user wants to release
/// it as a fact.
fn position_and_release(
    conn: &mut Connection,
    version: brain_core::ids::SourceVersionId,
) -> Proposal {
    let mut position = draft(version, 100, Content::FreeText(POSITION.into()));
    position.ty = ClaimType::Event;
    position.position = free_text_position(version, 100).position;
    position.quotes[0].text = OTHER_QUOTE.into();
    record(conn, 1, &integrated(version, position.clone(), &[])).unwrap();

    let mut release = position;
    release.claim_id = claim_id(101);
    release.release = FactRelease::UserReleased;
    release.quotes[0].text = "Ende.".into();
    let existing = wiki_repo::existing_claims(&mut Raw(conn), uuid(2)).unwrap();
    let mut proposal = check(version, release, &existing);
    assert_eq!(
        proposal.checked().unwrap().disposition,
        Disposition::ReleaseExisting { to: claim_id(100) }
    );
    proposal.integrate(&Actor::User, now()).unwrap();
    proposal
}

fn revise(conn: &Connection, text: &str) {
    let first = wiki_repo::current_revision(&mut Raw(conn), claim_id(100))
        .unwrap()
        .unwrap();
    let content = Content::FreeText(text.into());
    wiki_repo::append_revision(
        conn,
        units(),
        &NewRevision {
            id: uuid(9_000),
            claim_id: claim_id(100),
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
}

// ---- a release applies to the content that was checked ----

#[test]
fn a_release_is_not_applied_to_content_that_changed_after_the_duplicate_check() {
    let (mut conn, version) = seeded();
    let proposal = position_and_release(&mut conn, version);
    revise(&conn, "Das Pendel schwingt gedämpft.");

    let result = record(&mut conn, 2, &proposal);

    assert!(result.is_err(), "{result:?}");
    let target = wiki_repo::claim(&mut Raw(&conn), claim_id(100)).unwrap();
    assert_eq!(target.kind, ClaimKind::Position, "not promoted");
    assert_eq!(target.fact_release, FactRelease::None);
    assert_eq!(
        wiki_repo::quotes_of_claim(&mut Raw(&conn), claim_id(100))
            .unwrap()
            .len(),
        1,
        "the quotes checked against the old text are not attached to the new text"
    );
    assert_eq!(rows(&conn, "proposal"), 1, "nothing of the decision stays");
}

#[test]
fn a_release_still_applies_when_a_later_revision_kept_the_checked_content() {
    let (mut conn, version) = seeded();
    let proposal = position_and_release(&mut conn, version);
    revise(&conn, POSITION);

    assert!(record(&mut conn, 2, &proposal).is_ok());

    let target = wiki_repo::claim(&mut Raw(&conn), claim_id(100)).unwrap();
    assert_eq!(target.kind, ClaimKind::Fact);
    assert_eq!(target.fact_release, FactRelease::UserReleased);
}

// ---- one proposal id, one proposal ----

fn checked_pendulum(version: brain_core::ids::SourceVersionId, claim: u128) -> Proposal {
    check(
        version,
        draft(version, claim, Content::Structured(pendulum(0.5))),
        &[],
    )
}

fn assert_first_proposal_untouched(conn: &Connection, claim: ClaimId) {
    assert_eq!(
        rows(conn, "claim"),
        0,
        "no claim of the conflicting proposal"
    );
    assert_eq!(rows(conn, "claim_revision"), 0);
    assert_eq!(rows(conn, "quote"), 0);
    assert_eq!(rows(conn, "proposal"), 1);
    let (stage, claim_column, draft): (String, Option<String>, String) = conn
        .query_row(
            "SELECT stage, claim_id, claim_draft FROM proposal",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!((stage.as_str(), claim_column), ("checked", None));
    assert!(draft.contains(&claim.to_string()), "the first draft stays");
}

#[test]
fn a_proposal_id_used_for_a_different_draft_is_refused_and_nothing_is_written() {
    let (mut conn, version) = seeded();
    record(&mut conn, 1, &checked_pendulum(version, 100)).unwrap();
    let other = integrated(
        version,
        draft(version, 101, Content::Structured(pendulum_length())),
        &[],
    );
    assert_eq!(other.stage(), Stage::Integrated);

    let result = record(&mut conn, 1, &other);

    assert!(
        matches!(result, Err(StoreError::Invalid { .. })),
        "{result:?}"
    );
    assert_first_proposal_untouched(&conn, claim_id(100));
}

#[test]
fn a_proposal_id_used_by_a_different_actor_is_refused_and_nothing_is_written() {
    let (mut conn, version) = seeded();
    record(&mut conn, 1, &checked_pendulum(version, 100)).unwrap();
    let mut by_assistant = draft(version, 100, Content::Structured(pendulum(0.5)));
    by_assistant.actor = Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(uuid(77)),
    };
    let proposal = integrated(version, by_assistant, &[]);

    let result = record(&mut conn, 1, &proposal);

    assert!(
        matches!(result, Err(StoreError::Invalid { .. })),
        "{result:?}"
    );
    assert_first_proposal_untouched(&conn, claim_id(100));
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM proposal WHERE actor_kind = 'user'",
            &[]
        ),
        1
    );
}
