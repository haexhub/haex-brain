//! Persisting intake decisions: one transaction per decision, rejections with their reason,
//! repeats that attach support, releases (T030, T048, FR-004, FR-005, FR-058, FR-091).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::claim::{ClaimClass, ClaimKind, ClaimStatus, EvidenceStatus, FactRelease};
use brain_core::ids::{ModelIdentityId, QuoteId};
use brain_core::intake::{Content, Disposition, Stage};
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, Author, QuoteRef, Recorded};
use brain_store::StoreError;
use common::fixtures::*;
use common::test_db;

// ---- an intake decision is one transaction ----

#[test]
fn an_integrated_proposal_persists_claim_revision_value_quote_and_frame() {
    let (test, version) = seeded();
    let draft = with_frame(draft(version, 100, Content::Structured(pendulum(0.5))));
    let proposal = integrated(version, draft, &[]);
    let recorded = record(&test, 1, &proposal).unwrap();
    assert_eq!(recorded, Recorded::NewClaim(claim_id(100)));

    let claim = test.read(|db| wiki_repo::claim(db, claim_id(100))).unwrap();
    assert_eq!(claim.status, ClaimStatus::Integrated);
    assert_eq!(claim.kind, ClaimKind::Fact);
    assert_eq!(claim.class, ClaimClass::Structured);
    assert_eq!(claim.evidence_status, Some(EvidenceStatus::SingleSource));
    assert_eq!(claim.recorded_at, Some(now()));
    assert!(!claim.frame_independent);

    let revision = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(revision.parent, None);
    assert_eq!(revision.content, Content::Structured(pendulum(0.5)));
    assert_eq!(revision.author, Author::User);
    assert_eq!(revision.at, now());

    let quotes = test
        .read(|db| wiki_repo::quotes_of_claim(db, claim_id(100)))
        .unwrap();
    assert_eq!(quotes.len(), 1);
    let QuoteRef::Present(quote) = &quotes[0] else {
        panic!("the quote is present");
    };
    assert_eq!(quote.source_version, version);
    assert_eq!(quote.text, QUOTE);
    assert_eq!(quote.language, "de");
    assert_eq!(quote.verified_at, now());
    assert_eq!(quote.verified_on_device, common::DEVICE);
    assert_eq!(quote.verifier_version, brain_core::quote::VERIFIER_VERSION);
    let accepted = &proposal.checked().unwrap().quotes[0];
    assert_eq!(quote.id, accepted.id);
    assert_eq!(
        quote.id,
        QuoteId::derive_in_extraction(&quote.source_extraction, &quote.normalized_span)
    );
    assert_eq!(&SOURCE_TEXT[quote.archived_span.clone()], QUOTE);

    assert_eq!(
        test.count(
            "SELECT count(*) FROM claim_frame WHERE basis = 'stated_by_source'",
            &[]
        ),
        1
    );
    let stage: String = test.one(
        "SELECT stage FROM proposal WHERE id = ?1",
        &[&uuid(1).to_string()],
    );
    assert_eq!(stage, "integrated");
}

#[test]
fn a_rejected_proposal_is_recorded_with_its_reason_and_adds_no_claim() {
    let (test, version) = seeded();
    let mut bad = draft(version, 100, Content::Structured(pendulum(0.5)));
    bad.quotes[0].text =
        "Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 9,00 kg".into();
    let proposal = check(version, bad, &[]);
    assert_eq!(proposal.stage(), Stage::Rejected);

    assert_eq!(record(&test, 1, &proposal).unwrap(), Recorded::Rejected);
    assert_eq!((test.rows("claim"), test.rows("quote")), (0, 0));
    let (stage, reason): (String, String) =
        test.row("SELECT stage, rejection_reason FROM proposal", &[], |r| {
            Ok((r.get(0)?, r.get(1)?))
        });
    assert_eq!(stage, "rejected");
    assert_eq!(reason, proposal.rejection().unwrap().describe());
    assert!(!reason.is_empty());
}

#[test]
fn a_checked_proposal_waits_as_a_proposal_and_is_integrated_by_the_same_row() {
    let (test, version) = seeded();
    let agent = Actor::agent("helper", AccessLevel::ReadPropose).unwrap();
    let mut proposed = draft(version, 100, Content::Structured(pendulum(0.5)));
    proposed.actor = agent;
    let mut proposal = check(version, proposed, &[]);
    assert_eq!(proposal.stage(), Stage::Checked);

    assert_eq!(record(&test, 1, &proposal).unwrap(), Recorded::Pending);
    assert_eq!(test.rows("claim"), 0);
    let (kind, reference, level): (String, String, String) = test.row(
        "SELECT actor_kind, actor_ref, actor_level FROM proposal",
        &[],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    );
    assert_eq!(
        (kind.as_str(), reference.as_str(), level.as_str()),
        ("agent", "helper", "read_propose")
    );

    proposal.integrate(&Actor::User, now()).unwrap();
    assert_eq!(
        record(&test, 1, &proposal).unwrap(),
        Recorded::NewClaim(claim_id(100))
    );
    assert_eq!(test.rows("proposal"), 1);
    let (stage, claim): (String, String) =
        test.row("SELECT stage, claim_id FROM proposal", &[], |r| {
            Ok((r.get(0)?, r.get(1)?))
        });
    assert_eq!(
        (stage.as_str(), claim.as_str()),
        ("integrated", claim_id(100).to_string().as_str())
    );
    let revision = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(
        revision.author,
        Author::Model {
            reference: "agent:helper".into()
        }
    );
}

#[test]
fn an_assistant_proposal_is_authored_by_its_model_identity() {
    let (test, version) = seeded();
    let model = ModelIdentityId::from_uuid(uuid(77));
    let mut proposed = draft(version, 100, Content::Structured(pendulum(0.5)));
    proposed.actor = Actor::Assistant {
        model_identity_id: model,
    };
    let proposal = integrated(version, proposed, &[]);
    record(&test, 1, &proposal).unwrap();
    let revision = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(
        revision.author,
        Author::Model {
            reference: model.to_string()
        }
    );
}

#[test]
fn a_failure_in_the_middle_of_a_decision_leaves_nothing_behind() {
    let (test, version) = seeded();
    let mut broken = draft(version, 100, Content::Structured(pendulum(0.5)));
    broken.derived = true;
    broken.derived_from = vec![claim_id(555)];
    let proposal = integrated(version, broken, &[]);

    let error = record(&test, 1, &proposal).unwrap_err();
    assert!(matches!(error, StoreError::Crdt(_)), "{error:?}");
    for table in [
        "claim",
        "claim_revision",
        "structured_value",
        "quote",
        "claim_quote",
        "proposal",
    ] {
        assert_eq!(test.rows(table), 0, "{table} was rolled back");
    }
}

#[test]
fn a_quote_of_an_unknown_source_version_rolls_the_whole_decision_back() {
    let (_, version) = seeded();
    let proposal = integrated(
        version,
        draft(version, 100, Content::Structured(pendulum(0.5))),
        &[],
    );
    // Persist against a database that has never seen the version.
    let empty = test_db();
    seed_wiki(&empty);
    let error = record(&empty, 1, &proposal).unwrap_err();
    assert!(
        matches!(
            error,
            StoreError::NotFound {
                what: "source version",
                ..
            }
        ),
        "{error:?}"
    );
    for table in [
        "claim",
        "claim_revision",
        "structured_value",
        "quote",
        "proposal",
    ] {
        assert_eq!(empty.rows(table), 0, "{table}");
    }
}

#[test]
fn recording_the_same_decision_twice_does_not_duplicate_anything() {
    let (test, version) = seeded();
    let proposal = integrated(
        version,
        draft(version, 100, Content::Structured(pendulum(0.5))),
        &[],
    );
    record(&test, 1, &proposal).unwrap();
    assert!(
        record(&test, 1, &proposal).is_err(),
        "the claim id exists already"
    );
    assert_eq!(
        (
            test.rows("claim"),
            test.rows("claim_revision"),
            test.rows("proposal")
        ),
        (1, 1, 1)
    );
}

#[test]
fn a_repeated_claim_attaches_the_new_quote_instead_of_a_second_claim() {
    let (test, version) = seeded();
    let first = integrated(
        version,
        draft(version, 100, Content::Structured(pendulum(0.5))),
        &[],
    );
    record(&test, 1, &first).unwrap();

    let second_source = add_source(&test, 11, "file:copy.txt");
    let second_version = add_version(&test, second_source, SOURCE_TEXT.as_bytes());
    let existing = test
        .read(|db| wiki_repo::existing_claims(db, uuid(2)))
        .unwrap();
    assert_eq!(existing.len(), 1);
    assert_eq!(existing[0].id, claim_id(100));
    assert!(existing[0].frame_independent);

    let repeat = draft(second_version, 101, Content::Structured(pendulum(0.5)));
    let mut proposal = check(second_version, repeat, &existing);
    let Disposition::AttachSupport { to } = proposal.checked().unwrap().disposition else {
        panic!("a repeat attaches support");
    };
    assert_eq!(to, claim_id(100));
    proposal.integrate(&Actor::User, now()).unwrap();
    assert_eq!(
        record(&test, 2, &proposal).unwrap(),
        Recorded::AttachedSupport { to }
    );

    assert_eq!(test.rows("claim"), 1);
    assert_eq!(
        test.read(|db| wiki_repo::quotes_of_claim(db, claim_id(100)))
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        test.rows("quote"),
        2,
        "same span, other source version: another quote"
    );
}

#[test]
fn the_same_quote_span_supports_several_claims() {
    let (test, version) = seeded();
    let first = integrated(
        version,
        draft(version, 100, Content::Structured(pendulum(0.5))),
        &[],
    );
    record(&test, 1, &first).unwrap();
    let other = integrated(
        version,
        draft(version, 101, Content::Structured(pendulum_length())),
        &[],
    );
    // A different value under the same quote is a different claim; the quote row is shared.
    record(&test, 2, &other).unwrap();
    assert_eq!(test.rows("claim"), 2);
    assert_eq!(test.rows("quote"), 1);
    assert_eq!(test.rows("claim_quote"), 2);
}

#[test]
fn a_user_release_of_an_existing_position_promotes_it_to_a_fact_and_keeps_its_history() {
    let (test, version) = seeded();
    let mut position = draft(
        version,
        100,
        Content::FreeText("Das Pendel wird ausgelenkt.".into()),
    );
    position.ty = brain_core::claim::ClaimType::Event;
    position.position = free_text_position(version, 100).position;
    position.quotes[0].text = OTHER_QUOTE.into();
    let first = integrated(version, position.clone(), &[]);
    record(&test, 1, &first).unwrap();
    let before = test.read(|db| wiki_repo::claim(db, claim_id(100))).unwrap();
    assert_eq!(
        (before.kind, before.evidence_status),
        (ClaimKind::Position, None)
    );

    let mut release = position;
    release.claim_id = claim_id(101);
    release.release = FactRelease::UserReleased;
    release.quotes[0].text = "Ende.".into();
    let existing = test
        .read(|db| wiki_repo::existing_claims(db, uuid(2)))
        .unwrap();
    let mut proposal = check(version, release, &existing);
    assert_eq!(
        proposal.checked().unwrap().disposition,
        Disposition::ReleaseExisting { to: claim_id(100) }
    );
    proposal.integrate(&Actor::User, now()).unwrap();
    assert_eq!(
        record(&test, 2, &proposal).unwrap(),
        Recorded::ReleasedExisting { to: claim_id(100) }
    );

    let after = test.read(|db| wiki_repo::claim(db, claim_id(100))).unwrap();
    assert_eq!(after.kind, ClaimKind::Fact);
    assert_eq!(after.fact_release, FactRelease::UserReleased);
    assert_eq!(after.evidence_status, Some(EvidenceStatus::SingleSource));
    assert_eq!(test.rows("claim"), 1);
    assert_eq!(
        test.read(|db| wiki_repo::revisions(db, claim_id(100)))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        test.read(|db| wiki_repo::quotes_of_claim(db, claim_id(100)))
            .unwrap()
            .len(),
        2
    );
}
