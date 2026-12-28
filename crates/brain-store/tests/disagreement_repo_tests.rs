//! Storing disagreements and the user's own positions (T081, T082, FR-015 to FR-017, FR-055).

mod common;

use brain_core::actor::Actor;
use brain_core::claim::{ClaimKind, ClaimStatus, ClaimType, EvidenceStatus, StructuredValue};
use brain_core::conflict::{
    detect, Candidate, Certainty, ComparedClaim, Decision, Disagreement, Finding, Reason, Rules,
    Status,
};
use brain_core::ids::{BlobId, ClaimId, SourceVersionId};
use brain_core::intake::Content;
use brain_core::model_identity::ModelIdentity;
use brain_store::db::Transactions;
use brain_store::disagreement_repo::*;
use brain_store::model_repo::{add_model_record, ModelRecord};
use brain_store::wiki_repo;
use common::fixtures::*;
use common::replicas::{replica, sync};
use common::{failure, plain_db, read_both, TestDb};

/// Two claims about the pendulum in the store and what the check finds between them: two masses, or
/// a free-text claim that a model says contradicts the first mass.
fn contradicting(test: &TestDb, suggestion: Option<&str>) -> Disagreement {
    seed_wiki(test);
    let version = seed_source(test);
    let first = compared(100, Some(pendulum(0.5)));
    let mut second = compared(101, Some(pendulum(0.7)));
    add_structured_claim(test, version, 100, 0.5);
    let mut candidates = Vec::new();
    match suggestion {
        None => {
            // The quote gives one mass only; the store does not compare the contents.
            add_length_claim(test, version);
        }
        Some(explanation) => {
            add_free_text_claim(test, version, 101, "Ein leichtes Gerät.");
            test.write(|tx| add_model_record(tx, &suggesting_record()))
                .unwrap();
            second.value = None;
            second.kind = ClaimKind::Position;
            candidates.push(Candidate {
                claims: [first.id, second.id],
                explanation: explanation.to_owned(),
                record: uuid(1),
            });
        }
    }
    let rules = Rules {
        units: units(),
        confirmed_frames: &Default::default(),
    };
    match detect(&rules, &second, &[first], &candidates, now()).as_slice() {
        [Finding::Disagreement(found)] => found.clone(),
        other => panic!("one disagreement: {other:?}"),
    }
}

/// The model output a suggestion is from.
fn suggesting_record() -> ModelRecord {
    ModelRecord {
        id: uuid(1),
        actor: Actor::User,
        purpose: "suggest_conflicts".into(),
        identity: ModelIdentity::new("qwen", "3-8b", "f", "s").unwrap(),
        settings: serde_json::json!({}),
        input_fingerprint: BlobId::of(b"input"),
        made_from: Default::default(),
        output: "{}".into(),
        at: now(),
    }
}

fn add_length_claim(test: &TestDb, version: SourceVersionId) {
    let draft = draft(version, 101, Content::Structured(pendulum_length()));
    record(test, 101, &integrated(version, draft, &[])).unwrap();
}

fn compared(n: u128, value: Option<StructuredValue>) -> ComparedClaim {
    ComparedClaim {
        id: claim_id(n),
        ty: ClaimType::MeasuredValue,
        kind: ClaimKind::Fact,
        value,
        frames: Default::default(),
        valid_from: None,
        valid_to: None,
    }
}

fn standing(test: &TestDb, n: u128) -> (ClaimStatus, Option<EvidenceStatus>) {
    let claim = test.read(|db| wiki_repo::claim(db, claim_id(n))).unwrap();
    (claim.status, claim.evidence_status)
}

fn open_of(test: &TestDb, n: u128) -> Vec<Disagreement> {
    read_both!(test, |db| open_disagreements_of(db, claim_id(n))).unwrap()
}

fn stored(test: &TestDb, found: &Disagreement) -> Disagreement {
    read_both!(test, |db| disagreement(db, found.id)).unwrap()
}

#[test]
fn a_found_disagreement_reads_back_and_marks_both_claims() {
    let test = common::test_db();
    let found = contradicting(&test, None);
    test.write(|tx| add_disagreement(tx, &found)).unwrap();
    assert_eq!(stored(&test, &found), found);
    for n in [100, 101] {
        assert_eq!(
            standing(&test, n),
            (ClaimStatus::Disagreeing, Some(EvidenceStatus::Contested))
        );
        assert_eq!(open_of(&test, n), std::slice::from_ref(&found));
    }
}

#[test]
fn a_suggestion_keeps_its_explanation_and_a_position_gets_no_evidence_status() {
    let test = common::test_db();
    let found = contradicting(&test, Some("Der Text nennt eine andere Masse."));
    assert_eq!(found.certainty, Certainty::Possible);
    test.write(|tx| add_disagreement(tx, &found)).unwrap();
    assert_eq!(
        stored(&test, &found).reason,
        Reason::Suggested {
            explanation: "Der Text nennt eine andere Masse.".into(),
            record: Some(uuid(1)),
        }
    );
    assert_eq!(standing(&test, 101), (ClaimStatus::Disagreeing, None));
}

/// Before 0013 a suggestion was stored without its output.
#[test]
fn a_suggestion_from_before_the_records_is_read_and_settled_but_not_written() {
    let test = common::test_db();
    let mut found = contradicting(&test, Some("Eine andere Masse."));
    let Reason::Suggested { record, .. } = &mut found.reason else {
        panic!("a suggestion");
    };
    *record = None;
    assert!(test.write(|tx| add_disagreement(tx, &found)).is_err());
    test.write(|tx| {
        tx.execute(
            "INSERT INTO disagreement (id, claim_a, claim_b, reason, explanation, certainty,
                                       detector, detected_at)
             VALUES (?1, ?2, ?3, 'suggested', 'Eine andere Masse.', 'possible',
                     'candidate_model', ?4)",
            rusqlite::params![
                found.id.to_string(),
                found.claims[0].to_string(),
                found.claims[1].to_string(),
                brain_store::time::to_text(found.detected_at),
            ],
        )
        .map(|_| ())
        .map_err(brain_store::StoreError::from)
    })
    .unwrap();
    let open = read_both!(test, |db| open_disagreements(db, None)).unwrap();
    assert_eq!(open, std::slice::from_ref(&found));
    found.dismiss(&Actor::User, at(2_000_000)).unwrap();
    test.write(|tx| save_settlement(tx, &found, uuid(9_000)))
        .unwrap();
    assert_eq!(stored(&test, &found), found);
}

#[test]
fn open_disagreements_are_listed_by_wiki() {
    let test = common::test_db();
    let found = contradicting(&test, None);
    test.write(|tx| add_disagreement(tx, &found)).unwrap();
    let list = |wiki| read_both!(test, |db| open_disagreements(db, wiki)).unwrap();
    assert_eq!(list(None), std::slice::from_ref(&found));
    assert_eq!(list(Some(uuid(2))), [found]);
    assert_eq!(list(Some(uuid(999))), []);
}

#[test]
fn every_settlement_reads_back_and_leaves_the_list() {
    let decisions: [Option<Decision>; 4] = [
        Some(Decision::Trust(claim_id(101))),
        Some(Decision::HoldBoth),
        Some(Decision::OwnPosition("Beide Waagen sind ungenau.".into())),
        None,
    ];
    for decision in decisions {
        let test = common::test_db();
        let mut found = contradicting(&test, None);
        test.write(|tx| add_disagreement(tx, &found)).unwrap();
        match decision {
            Some(decision) => found
                .decide(&Actor::User, decision, "nachgemessen", at(2_000_000))
                .unwrap(),
            None => found.dismiss(&Actor::User, at(2_000_000)).unwrap(),
        }
        test.write(|tx| save_settlement(tx, &found, uuid(9_000)))
            .unwrap();
        assert_eq!(stored(&test, &found), found);
        assert_eq!(
            test.read(|db| open_disagreements(db, None)).unwrap(),
            Vec::<Disagreement>::new()
        );
        assert_eq!(open_of(&test, 100), []);
    }
}

/// The times are stored as text, where the year 10000 sorts before 9999.
#[test]
fn a_correction_holds_also_past_the_year_9999() {
    let test = common::test_db();
    let mut found = contradicting(&test, None);
    test.write(|tx| add_disagreement(tx, &found)).unwrap();
    for (row, clock) in [(9_000, 253_402_300_799), (9_001, 0)] {
        found.dismiss(&Actor::User, at(clock)).unwrap();
        test.write(|tx| save_settlement(tx, &found, uuid(row)))
            .unwrap();
    }
    assert_eq!(stored(&test, &found), found);
}

#[test]
fn the_users_own_position_stands_next_to_both_claims() {
    let test = common::test_db();
    let mut found = contradicting(&test, None);
    test.write(|tx| add_disagreement(tx, &found)).unwrap();
    let own = Decision::OwnPosition("Beide Waagen sind ungenau.".into());
    found
        .decide(&Actor::User, own, "nachgemessen", at(2_000_000))
        .unwrap();
    test.write(|tx| save_settlement(tx, &found, uuid(9_000)))
        .unwrap();
    let positions = read_both!(test, |db| user_positions_on_page(db, page_id(PAGE))).unwrap();
    assert_eq!(
        positions,
        [UserPosition {
            id: uuid(9_000),
            text: "Beide Waagen sind ungenau.".into(),
            at: at(2_000_000),
            about: vec![claim_id(100), claim_id(101)],
        }]
    );
    assert!(test
        .read(|db| user_positions_on_page(db, page_id(FRAME)))
        .unwrap()
        .is_empty());
}

#[test]
fn two_devices_that_settle_the_same_disagreement_agree_after_a_sync() {
    let (a, b) = (replica("dispute-a"), replica("dispute-b"));
    let found = contradicting(&a, None);
    a.write(|tx| add_disagreement(tx, &found)).unwrap();
    sync(&a, &b);
    assert_eq!(stored(&b, &found), found);

    let settle = |test: &TestDb, position, change: &dyn Fn(&mut Disagreement)| {
        let mut settled = found.clone();
        change(&mut settled);
        test.write(|tx| save_settlement(tx, &settled, uuid(position)))
            .unwrap();
        settled
    };
    settle(&a, 9_000, &|d| {
        let trust = Decision::Trust(ClaimId::from_uuid(uuid(100)));
        d.decide(&Actor::User, trust, "Waage", at(2_000_000))
            .unwrap()
    });
    let last = settle(&b, 9_001, &|d| {
        d.dismiss(&Actor::User, at(2_000_100)).unwrap()
    });
    sync(&a, &b);
    sync(&b, &a);
    assert_eq!(stored(&a, &found), stored(&b, &found));
    assert_eq!(stored(&a, &found).status, last.status);
    assert!(matches!(last.status, Status::DismissedAsFalseAlarm { .. }));
    let replaced = a.read(|db| replaced_settlements(db, found.id)).unwrap();
    assert_eq!(replaced.len(), 1, "both devices' settlements are on record");
}

#[test]
fn the_schema_changes_and_deletes_nothing() {
    let conn = plain_db();
    assert!(common::synced_rows::insert_all(&conn, &[]).is_empty());
    for (sql, reason) in [
        (
            "UPDATE disagreement SET reason = 'different_values'",
            "append-only",
        ),
        ("UPDATE disagreement SET claim_a = 'c0'", "never change"),
        ("DELETE FROM disagreement", "no routine deletion"),
        (
            "UPDATE disagreement_settlement SET status = 'decided'",
            "append-only",
        ),
        (
            "UPDATE disagreement_settlement SET disagreement_id = 'x'",
            "never changes",
        ),
        ("DELETE FROM disagreement_settlement", "no routine deletion"),
        ("UPDATE user_position SET text = 'anders'", "append-only"),
        ("DELETE FROM user_position_claim", "no routine deletion"),
        ("DELETE FROM user_position", "no routine deletion"),
        (
            "INSERT INTO disagreement (id, claim_a, claim_b, reason, certainty, detector,
                                       detected_at)
             VALUES ('dg2', 'c2', 'c1', 'unclear', 'possible', 'structured_rule', 't')",
            "CHECK",
        ),
        (
            "INSERT INTO user_position (id, text, holder, at) VALUES ('up2', 'x', 'agent', 't')",
            "CHECK",
        ),
    ] {
        let message = failure(&conn, sql, &[]);
        assert!(message.contains(reason), "{sql}: {message}");
    }
}

#[test]
fn only_live_structured_facts_of_the_wiki_are_compared() {
    let test = common::test_db();
    seed_wiki(&test);
    let version = seed_source(&test);
    add_structured_claim(&test, version, 100, 0.5);
    add_length_claim(&test, version);
    add_free_text_claim(&test, version, 102, "Ein leichtes Gerät.");
    test.write(|tx| wiki_repo::set_claim_status(tx, claim_id(101), ClaimStatus::Retired))
        .unwrap();
    let list = |wiki| read_both!(test, |db| wiki_repo::compared_claims(db, wiki)).unwrap();
    assert_eq!(list(uuid(2)), [compared(100, Some(pendulum(0.5)))]);
    assert_eq!(list(uuid(999)), []);
}

/// Both devices hold both claims and find the disagreement on their own, before they sync.
#[test]
fn a_device_that_finds_it_later_does_not_reopen_what_the_user_settled() {
    let (a, b) = (replica("reopen-a"), replica("reopen-b"));
    let found = contradicting(&a, None);
    sync(&a, &b);
    a.write(|tx| add_disagreement(tx, &found)).unwrap();
    let mut settled = found.clone();
    settled.dismiss(&Actor::User, at(2_000_000)).unwrap();
    a.write(|tx| save_settlement(tx, &settled, uuid(9_000)))
        .unwrap();
    let later = Disagreement {
        detected_at: at(3_000_000),
        ..found.clone()
    };
    b.write(|tx| add_disagreement(tx, &later)).unwrap();
    sync(&a, &b);
    sync(&b, &a);
    assert_eq!(stored(&a, &found).status, settled.status);
    assert_eq!(stored(&b, &found).status, settled.status);
}
