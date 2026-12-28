//! Review regressions for recording intake decisions: a duplicate only applies to the content that
//! was checked (FR-004, FR-058), and a proposal id belongs to one proposal (FR-005).

mod common;

use brain_core::actor::Actor;
use brain_core::claim::{ClaimKind, ClaimType, FactRelease};
use brain_core::ids::{ClaimId, ModelIdentityId};
use brain_core::intake::{Content, Disposition, Proposal, Stage};
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::TestDb;

const POSITION: &str = "Das Pendel wird ausgelenkt.";

/// A checked duplicate that either adds evidence or releases the position as a fact.
fn position_and_duplicate(
    test: &TestDb,
    version: brain_core::ids::SourceVersionId,
    release: FactRelease,
) -> Proposal {
    let mut position = draft(version, 100, Content::FreeText(POSITION.into()));
    position.ty = ClaimType::Event;
    position.position = free_text_position(version, 100).position;
    position.quotes[0].text = OTHER_QUOTE.into();
    record(test, 1, &integrated(version, position.clone(), &[])).unwrap();

    let mut duplicate = position;
    duplicate.claim_id = claim_id(101);
    duplicate.release = release;
    duplicate.quotes[0].text = "Ende.".into();
    let existing = test
        .read(|db| wiki_repo::existing_claims(db, uuid(2)))
        .unwrap();
    let mut proposal = check(version, duplicate, &existing);
    assert_eq!(
        proposal.checked().unwrap().disposition,
        if release == FactRelease::UserReleased {
            Disposition::ReleaseExisting { to: claim_id(100) }
        } else {
            Disposition::AttachSupport { to: claim_id(100) }
        }
    );
    proposal.integrate(&Actor::User, now()).unwrap();
    proposal
}

fn revise(test: &TestDb, text: &str) {
    let first = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    let content = Content::FreeText(text.into());
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id: uuid(9_000),
                claim_id: claim_id(100),
                parent: Some(first.id),
                content: &content,
                position: first.position.as_ref(),
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "edit",
                at: at(2_000_000),
            },
        )
    })
    .unwrap();
}

#[test]
fn a_duplicate_is_not_applied_to_content_that_changed_after_the_check() {
    for release in [FactRelease::None, FactRelease::UserReleased] {
        let (test, version) = seeded();
        let proposal = position_and_duplicate(&test, version, release);
        revise(&test, "Das Pendel schwingt gedämpft.");

        let result = record(&test, 2, &proposal);

        assert!(
            matches!(
                result,
                Err(StoreError::Invalid {
                    field: "decision",
                    ..
                })
            ),
            "{result:?}"
        );
        let target = test.read(|db| wiki_repo::claim(db, claim_id(100))).unwrap();
        assert_eq!(target.kind, ClaimKind::Position, "not promoted");
        assert_eq!(target.fact_release, FactRelease::None);
        assert_eq!(
            test.read(|db| wiki_repo::quotes_of_claim(db, claim_id(100)))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(test.rows("proposal"), 1, "nothing of the decision stays");
    }
}

#[test]
fn a_duplicate_still_applies_when_a_later_revision_kept_the_checked_content() {
    for (release, kind) in [
        (FactRelease::None, ClaimKind::Position),
        (FactRelease::UserReleased, ClaimKind::Fact),
    ] {
        let (test, version) = seeded();
        let proposal = position_and_duplicate(&test, version, release);
        revise(&test, POSITION);

        record(&test, 2, &proposal).unwrap();

        let target = test.read(|db| wiki_repo::claim(db, claim_id(100))).unwrap();
        assert_eq!(target.kind, kind);
        assert_eq!(target.fact_release, release);
        assert_eq!(
            test.read(|db| wiki_repo::quotes_of_claim(db, claim_id(100)))
                .unwrap()
                .len(),
            2
        );
    }
}

// ---- one proposal id, one proposal ----

fn checked_pendulum(version: brain_core::ids::SourceVersionId, claim: u128) -> Proposal {
    check(
        version,
        draft(version, claim, Content::Structured(pendulum(0.5))),
        &[],
    )
}

fn assert_first_proposal_untouched(test: &TestDb, claim: ClaimId) {
    assert_eq!(
        test.rows("claim"),
        0,
        "no claim of the conflicting proposal"
    );
    assert_eq!(test.rows("claim_revision"), 0);
    assert_eq!(test.rows("quote"), 0);
    assert_eq!(test.rows("proposal"), 1);
    let (stage, claim_column, draft): (String, Option<String>, String) = test.row(
        "SELECT stage, claim_id, claim_draft FROM proposal",
        &[],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    );
    assert_eq!((stage.as_str(), claim_column), ("checked", None));
    assert!(draft.contains(&claim.to_string()), "the first draft stays");
}

#[test]
fn a_proposal_id_used_for_a_different_draft_is_refused_and_nothing_is_written() {
    let (test, version) = seeded();
    record(&test, 1, &checked_pendulum(version, 100)).unwrap();
    let other = integrated(
        version,
        draft(version, 101, Content::Structured(pendulum_length())),
        &[],
    );
    assert_eq!(other.stage(), Stage::Integrated);

    let result = record(&test, 1, &other);

    assert!(
        matches!(result, Err(StoreError::Invalid { .. })),
        "{result:?}"
    );
    assert_first_proposal_untouched(&test, claim_id(100));
}

#[test]
fn a_proposal_id_used_by_a_different_actor_is_refused_and_nothing_is_written() {
    let (test, version) = seeded();
    record(&test, 1, &checked_pendulum(version, 100)).unwrap();
    let mut by_assistant = draft(version, 100, Content::Structured(pendulum(0.5)));
    by_assistant.actor = Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(uuid(77)),
    };
    let proposal = integrated(version, by_assistant, &[]);

    let result = record(&test, 1, &proposal);

    assert!(
        matches!(result, Err(StoreError::Invalid { .. })),
        "{result:?}"
    );
    assert_first_proposal_untouched(&test, claim_id(100));
    assert_eq!(
        test.count(
            "SELECT count(*) FROM proposal WHERE actor_kind = 'user'",
            &[]
        ),
        1
    );
}
