//! A free-text position is stored with its holder (FR-054) and the date it was given (FR-060):
//! on every revision, on every device, and until its content is removed.

mod common;

use brain_core::actor::Actor;
use brain_core::claim::{ClaimType, FactRelease, PartialDate, Position};
use brain_core::ids::SourceVersionId;
use brain_core::intake::{Content, Disposition, Draft};
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Transactions;
use brain_store::history_removal::{remove_permanently, OwnerRemoval, RemovalTarget};
use brain_store::wiki_repo::{self, Author, NewRevision, Recorded, StoredRevision};
use brain_store::{StoreError, StoreResult};
use common::fixtures::*;
use common::replicas::{replica, sync};
use common::{TestDb, DEVICE};
use uuid::Uuid;

fn held_by(holder: &str, year: Option<i32>) -> Position {
    Position {
        holder: holder.into(),
        given_on: year.map(|year| PartialDate {
            year,
            month: None,
            day: None,
        }),
    }
}

fn opinion(version: SourceVersionId, claim: u128, holder: &str) -> Draft {
    let mut draft = free_text_position(version, claim);
    draft.position = Some(held_by(holder, Some(2026)));
    draft
}

/// Checks `draft` against the stored claims, integrates it and records it as proposal `id`.
fn propose(test: &TestDb, id: u128, version: SourceVersionId, draft: Draft) -> Recorded {
    let existing = test
        .read(|db| wiki_repo::existing_claims(db, uuid(2)))
        .unwrap();
    record(test, id, &integrated(version, draft, &existing)).unwrap()
}

fn current(test: &TestDb, claim: u128) -> StoredRevision {
    test.read(|db| wiki_repo::current_revision(db, claim_id(claim)))
        .unwrap()
        .unwrap()
}

fn revise(
    test: &TestDb,
    claim: u128,
    id: Uuid,
    content: &Content,
    position: Option<&Position>,
) -> StoreResult<()> {
    let parent = current(test, claim).id;
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id,
                claim_id: claim_id(claim),
                parent: Some(parent),
                content,
                position,
                author: Author::User,
                reason: "corrected",
                at: at(2_000_000),
            },
        )
    })
}

fn is_position_error(result: &StoreResult<()>) -> bool {
    matches!(
        result,
        Err(StoreError::Invalid {
            field: "position",
            ..
        })
    )
}

#[test]
fn the_same_words_of_two_holders_stay_two_claims_and_each_names_its_holder() {
    let (test, version) = seeded();
    propose(&test, 1, version, opinion(version, 100, "Anna"));

    let of_ben = propose(&test, 2, version, opinion(version, 101, "Ben"));
    assert_eq!(of_ben, Recorded::NewClaim(claim_id(101)));
    let mut again = opinion(version, 102, "Anna");
    again.quotes[0].text = OTHER_QUOTE.into();
    assert_eq!(
        propose(&test, 3, version, again),
        Recorded::AttachedSupport { to: claim_id(100) }
    );

    for (claim, holder) in [(100, "Anna"), (101, "Ben")] {
        let expected = Some(held_by(holder, Some(2026)));
        assert_eq!(current(&test, claim).position, expected);
        let history = test
            .read(|db| wiki_repo::revisions(db, claim_id(claim)))
            .unwrap();
        assert_eq!(history[0].position, expected);
    }
}

#[test]
fn a_revision_of_a_position_needs_its_holder_and_an_assessment_also_its_date() {
    let (test, version) = seeded();
    propose(&test, 1, version, opinion(version, 100, "Anna"));
    let mut assessment = opinion(version, 101, "Institut");
    assessment.ty = ClaimType::Assessment;
    propose(&test, 2, version, assessment);
    let text = Content::FreeText("Ein Pendel ist nützlich.".into());

    let blank = held_by(" ", None);
    for position in [None, Some(&blank)] {
        let result = revise(&test, 100, uuid(9_000), &text, position);
        assert!(is_position_error(&result), "{result:?}");
    }
    let undated = held_by("Institut", None);
    let result = revise(&test, 101, uuid(9_000), &text, Some(&undated));
    assert!(is_position_error(&result), "{result:?}");
    assert_eq!(test.rows("claim_revision"), 2, "nothing was written");

    let ben = held_by("Ben", None);
    revise(&test, 100, uuid(9_000), &text, Some(&ben)).unwrap();
    assert_eq!(current(&test, 100).position, Some(ben));
}

#[test]
fn a_structured_revision_takes_its_holder_only_from_its_value() {
    let (test, version) = seeded();
    add_structured_claim(&test, version, 100, 0.5);
    let value = Content::Structured(pendulum(0.6));
    let anna = held_by("Anna", None);

    let result = revise(&test, 100, uuid(9_000), &value, Some(&anna));

    assert!(is_position_error(&result), "{result:?}");
}

#[test]
fn a_fact_released_from_free_text_needs_no_holder() {
    let (test, version) = seeded();
    let mut fact = free_text_position(version, 100);
    fact.ty = ClaimType::Event;
    fact.position = None;
    fact.release = FactRelease::UserReleased;
    propose(&test, 1, version, fact);

    let text = Content::FreeText("Das Pendel schwingt.".into());
    revise(&test, 100, uuid(9_000), &text, None).unwrap();

    assert_eq!(current(&test, 100).position, None);
}

#[test]
fn a_release_is_not_applied_when_the_holder_changed_after_the_duplicate_check() {
    let (test, version) = seeded();
    let mut position = opinion(version, 100, "Anna");
    position.ty = ClaimType::Event;
    propose(&test, 1, version, position.clone());
    let mut release = position.clone();
    release.claim_id = claim_id(101);
    release.release = FactRelease::UserReleased;
    let existing = test
        .read(|db| wiki_repo::existing_claims(db, uuid(2)))
        .unwrap();
    let mut proposal = check(version, release, &existing);
    assert_eq!(
        proposal.checked().unwrap().disposition,
        Disposition::ReleaseExisting { to: claim_id(100) }
    );
    proposal.integrate(&Actor::User, now()).unwrap();
    let ben = held_by("Ben", None);
    revise(&test, 100, uuid(9_000), &position.content, Some(&ben)).unwrap();

    let result = record(&test, 2, &proposal);

    assert!(
        matches!(result, Err(StoreError::Invalid { .. })),
        "{result:?}"
    );
}

#[test]
fn the_holder_reaches_the_other_device_and_goes_with_a_removed_revision() {
    let (a, version) = seeded();
    propose(&a, 1, version, opinion(version, 100, "Anna"));
    let first = current(&a, 100).id;
    let text = Content::FreeText("Ein Pendel ist nützlich.".into());
    let ben = held_by("Ben", None);
    revise(&a, 100, uuid(9_000), &text, Some(&ben)).unwrap();
    let b = replica("position-b");
    sync(&a, &b);
    let stored = |test: &TestDb| -> Option<String> {
        test.one(
            "SELECT position FROM claim_revision WHERE id = ?1",
            &[&first.to_string()],
        )
    };
    assert_eq!(current(&b, 100).position, Some(ben));
    assert!(stored(&b).unwrap().contains("Anna"));

    remove_permanently(
        &a,
        &MemoryBlobs::new(),
        DEVICE,
        &OwnerRemoval {
            actor: &Actor::User,
            reason: "personal data",
            at: at(9_000_000),
        },
        RemovalTarget::ClaimRevision(first),
    )
    .unwrap();
    sync(&a, &b);

    assert_eq!((stored(&a), stored(&b)), (None, None));
}
