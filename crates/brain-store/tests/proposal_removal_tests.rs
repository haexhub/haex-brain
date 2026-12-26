//! Review regression for permanent removal (FR-061, SC-006): the copies of removed content that
//! intake proposals keep in their draft go with it, while the proposals themselves stay.

mod common;

use brain_core::actor::Actor;
use brain_core::claim::{FactRelease, PartialDate, Position};
use brain_core::intake::{Content, Stage};
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Transactions;
use brain_store::history_removal::{remove_permanently, OwnerRemoval, RemovalTarget};
use brain_store::wiki_repo::{self, Author, NewRevision, Recorded};
use common::fixtures::*;
use common::opinions::*;
use common::{TestDb, DEVICE};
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

fn remove(test: &TestDb, target: RemovalTarget) {
    remove_permanently(test, &MemoryBlobs::new(), DEVICE, &owner(), target).unwrap();
}

/// Everything a proposal row keeps besides its identity and stage.
fn payload(test: &TestDb, proposal: Uuid) -> String {
    test.one(
        "SELECT claim_draft || check_results || coalesce(rejection_reason, '') || source_ref
         FROM proposal WHERE id = ?1",
        &[&proposal.to_string()],
    )
}

fn identity(test: &TestDb, proposal: Uuid) -> (String, String, Option<String>, String) {
    test.row(
        "SELECT actor_kind, stage, claim_id, proposed_at FROM proposal WHERE id = ?1",
        &[&proposal.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
}

#[test]
fn removing_a_source_version_removes_the_quotes_its_proposals_still_hold() {
    let (test, version) = seeded();
    let other_source = add_source(&test, 11, "file:other.txt");
    // Intake checks every quote against `SOURCE_TEXT`, so the other version holds it too.
    let other_version = add_version(&test, other_source, SOURCE_TEXT.as_bytes());
    // An integrated proposal, one that only waits as checked, and one of another version.
    add_structured_claim(&test, version, 100, 0.5);
    let waiting = check(
        version,
        draft(version, 101, Content::Structured(pendulum_length())),
        &[],
    );
    assert_eq!(waiting.stage(), Stage::Checked);
    record(&test, 2, &waiting).unwrap();
    add_structured_claim(&test, other_version, 102, 0.5);
    let (integrated, waiting, elsewhere) = (uuid(5_100), uuid(2), uuid(5_102));
    for proposal in [integrated, waiting, elsewhere] {
        assert!(payload(&test, proposal).contains(COPY), "precondition");
    }
    let before = (identity(&test, integrated), identity(&test, waiting));

    remove(&test, RemovalTarget::SourceVersion(version));

    for proposal in [integrated, waiting] {
        assert!(
            !payload(&test, proposal).contains(COPY),
            "a copy of the removed quote is left in proposal {proposal}"
        );
    }
    assert!(
        payload(&test, elsewhere).contains(COPY),
        "a proposal that cites another version keeps its draft"
    );
    assert_eq!(
        before,
        (identity(&test, integrated), identity(&test, waiting)),
        "the proposals keep their identity, stage and claim"
    );
    assert_eq!(
        test.count("SELECT count(*) FROM proposal_payload_removal", &[]),
        2,
        "each scrubbed proposal refers to the removal that scrubbed it"
    );
}

#[test]
fn removing_the_first_revision_of_a_claim_removes_its_content_from_the_creating_proposal() {
    let (test, version) = seeded();
    let claim = add_structured_claim(&test, version, 100, 0.5);
    add_structured_claim(&test, version, 101, 0.5);
    let first = test
        .read(|db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap();
    let content = Content::Structured(pendulum(0.6));
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id: uuid(9_000),
                claim_id: claim,
                parent: Some(first.id),
                content: &content,
                position: None,
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "edit",
                at: at(2_000_000),
            },
        )
    })
    .unwrap();
    let (creating, unrelated) = (uuid(5_100), uuid(5_101));
    assert!(payload(&test, creating).contains("0.5"), "precondition");
    let before = identity(&test, creating);

    remove(&test, RemovalTarget::ClaimRevision(first.id));

    let left = payload(&test, creating);
    assert!(
        !left.contains("0.5") && !left.contains(COPY),
        "the original content is left in the proposal: {left}"
    );
    assert_eq!(identity(&test, creating), before);
    assert!(
        payload(&test, unrelated).contains("0.5"),
        "the proposal of another claim is untouched"
    );
}

#[test]
fn a_removed_revision_takes_the_drafts_that_repeat_it_and_leaves_the_others() {
    let (test, version) = seeded();
    let attached = Recorded::AttachedSupport { to: claim_id(1) };
    add_opinion(&test, version, 1, "Erste Fassung.", "Anna");
    let first = correct_opinion(&test, 1, 9_001, "Zweite Fassung.", "Anna");
    assert_eq!(
        add_opinion(&test, version, 2, "Zweite Fassung.", "Anna"),
        attached
    );
    let second = correct_opinion(&test, 1, 9_002, "Dritte Fassung.", "Anna");
    assert_eq!(
        add_opinion(&test, version, 3, "Dritte Fassung.", "Anna"),
        attached
    );
    let left = |test: &TestDb| [1, 2, 3].map(|n| has_draft(test, n));

    remove(&test, RemovalTarget::ClaimRevision(second));
    assert_eq!(left(&test), [true, false, true]);
    assert_eq!(
        test.one::<String>(
            "SELECT removed_content_id FROM proposal_payload_removal",
            &[]
        ),
        second.to_string()
    );

    remove(&test, RemovalTarget::ClaimRevision(first));
    assert_eq!(left(&test), [false, false, true]);
}

#[test]
fn a_draft_stays_while_another_revision_says_the_same() {
    let (test, version) = seeded();
    add_opinion(&test, version, 1, "Erste Fassung.", "Anna");
    let first = correct_opinion(&test, 1, 9_001, "Zweite Fassung.", "Anna");
    correct_opinion(&test, 1, 9_002, "Erste Fassung.", "Anna");

    remove(&test, RemovalTarget::ClaimRevision(first));

    assert!(has_draft(&test, 1));
}

#[test]
fn a_draft_with_a_removed_holder_or_date_goes_although_the_words_stay() {
    let date = PartialDate {
        year: 2020,
        month: None,
        day: None,
    };
    for (holder, given_on) in [("Ben", None), ("Anna", Some(date))] {
        let (test, version) = seeded();
        add_opinion(&test, version, 1, "Erste Fassung.", "Anna");
        let position = Position {
            holder: holder.into(),
            given_on,
        };
        let first = correct_to(&test, 1, 9_001, "Erste Fassung.", &position);

        remove(&test, RemovalTarget::ClaimRevision(first));

        assert!(!has_draft(&test, 1), "{position:?}");
    }
}

#[test]
fn the_failed_checks_of_a_proposal_go_with_its_draft() {
    let (test, version) = seeded();
    let mut released = draft(version, 100, Content::Structured(pendulum(0.6)));
    released.release = FactRelease::UserReleased;
    record(&test, 1, &integrated(version, released, &[])).unwrap();
    let wrong = draft(version, 101, Content::Structured(pendulum(0.7)));
    let rejected = check(version, wrong, &[]);
    assert_eq!(rejected.stage(), Stage::Rejected);
    record(&test, 2, &rejected).unwrap();
    let before = [1, 2].map(|n| identity(&test, uuid(n)));
    let checks = |n: u128| -> String {
        test.one(
            "SELECT check_results || coalesce(rejection_reason, '') FROM proposal WHERE id = ?1",
            &[&uuid(n).to_string()],
        )
    };
    assert!(checks(1).contains("0.6"), "precondition: {}", checks(1));
    assert!(checks(2).contains("0.7"), "precondition: {}", checks(2));

    remove(&test, RemovalTarget::SourceVersion(version));

    assert!(!checks(1).contains("0.6"), "{}", checks(1));
    assert!(!checks(2).contains("0.7"), "{}", checks(2));
    assert_eq!([1, 2].map(|n| identity(&test, uuid(n))), before);
}
