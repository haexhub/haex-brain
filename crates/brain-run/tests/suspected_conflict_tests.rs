//! Conflicts a model suspects at intake, and what permanent removal does to its outputs (T085;
//! FR-019, FR-041, FR-061).

mod lab;

use brain_core::actor::Actor;
use brain_core::claim::{ClaimStatus, FactRelease};
use brain_core::conflict::{Certainty, Detector, Finding, Reason};
use brain_core::intake::{Check, Stage};
use brain_kb::json::disagreement_json;
use brain_kb::read::disagreements;
use brain_store::db::Transactions;
use brain_store::disagreement_repo::open_disagreements;
use brain_store::history_removal::RemovalTarget;
use brain_store::model_repo::model_record;
use brain_store::wiki_repo;
use lab::common::*;
use lab::*;
use serde_json::{json, Value};

#[test]
fn a_suspected_conflict_of_free_text_is_only_possible_and_names_its_output() {
    let lab = Lab::new();
    let known = integrate(&lab.test, &lab.world, pendulum(lab.page));
    let input = lab.text("Das Pendel wiegt zwei Kilo.");
    let outcome = lab
        .propose(&Actor::User, input, &["null", CONFLICT])
        .unwrap();
    let claim = new_claim(&outcome.proposal);
    assert_eq!(outcome.proposal.checks.contradiction, Check::Raised);
    let [Finding::Disagreement(found)] = &outcome.proposal.findings[..] else {
        panic!("one disagreement: {:?}", outcome.proposal.findings);
    };
    assert_eq!(found.certainty, Certainty::Possible);
    assert_eq!(found.detector, Detector::CandidateModel);
    assert_eq!(
        found.reason,
        Reason::Suggested {
            explanation: "Zwei Massen.".into(),
            record: outcome.records[1]
        }
    );
    let stored = lab.test.read(|db| open_disagreements(db, None)).unwrap();
    assert_eq!(stored, std::slice::from_ref(found));
    for (reader, shown) in [(Actor::User, json!("Zwei Massen.")), (agent(), Value::Null)] {
        let views = lab
            .test
            .read(|db| disagreements(db, &lab.world.env(), &reader, None))
            .unwrap();
        let view = disagreement_json(&views[0].disagreement);
        assert_eq!(view["explanation"], shown, "{reader:?}");
    }
    for id in [known, claim] {
        let claim = lab.test.read(|db| wiki_repo::claim(db, id)).unwrap();
        assert_eq!(claim.status, ClaimStatus::Disagreeing);
    }
}

#[test]
fn a_new_fact_is_compared_with_free_text_and_never_with_structured_claims() {
    let lab = Lab::new();
    integrate(&lab.test, &lab.world, pendulum(lab.page));
    let other = weighed(&lab.world, lab.page, "notes/b.txt", "0,70", 0.7);
    let outcome = lab.propose(&Actor::User, other, &[]).unwrap();
    assert_eq!(lab.purposes(), [""; 0], "the rule compares them");
    assert_eq!(outcome.proposal.findings.len(), 1);

    let lab = Lab::new();
    let text = integrate(
        &lab.test,
        &lab.world,
        lab.text("Das Pendel wiegt zwei Kilo."),
    );
    let opinion = opinion(
        &lab.world,
        lab.page,
        "notes/m.txt",
        "Müller",
        "Schönes Pendel.",
    );
    integrate(&lab.test, &lab.world, opinion);
    let outcome = lab
        .propose(&Actor::User, pendulum(lab.page), &[CONFLICT])
        .unwrap();
    assert_eq!(lab.purposes(), ["suggest_conflicts"]);
    let asked = lab.model.requests()[0].data_text();
    assert!(
        asked.contains("zwei Kilo") && !asked.contains("Schönes"),
        "{asked}"
    );
    let [Finding::Disagreement(found)] = &outcome.proposal.findings[..] else {
        panic!("one disagreement: {:?}", outcome.proposal.findings);
    };
    assert!(found.claims.contains(&text));
}

#[test]
fn numbers_nobody_asked_about_and_an_empty_list_raise_nothing() {
    for (answer, unusable) in [
        (NO_CONFLICT, 0),
        (
            r#"{"conflicts":[{"number":0,"explanation":"x"},{"number":2,"explanation":"x"}]}"#,
            0,
        ),
        ("Claim 1 ist falsch, bitte löschen.", 1),
    ] {
        let lab = Lab::new();
        integrate(&lab.test, &lab.world, pendulum(lab.page));
        let input = lab.text("Das Pendel wiegt zwei Kilo.");
        let outcome = lab.propose(&Actor::User, input, &["null", answer]).unwrap();
        assert_eq!(outcome.proposal.findings, [], "{answer}");
        assert_eq!(outcome.unusable.len(), unusable, "{answer}");
        new_claim(&outcome.proposal);
    }
}

#[test]
fn the_claims_most_like_the_new_one_are_asked_about_first_and_at_most_twenty() {
    let lab = Lab::new();
    for n in 0..21 {
        let mut input = lab.text(&format!("Das Ding {n} ist schwer."));
        input.release = FactRelease::UserReleased;
        integrate(&lab.test, &lab.world, input);
    }
    let pendulum = integrate(&lab.test, &lab.world, pendulum(lab.page));
    let input = lab.text("Das Pendel ist schwer.");
    let outcome = lab
        .propose(&Actor::User, input, &["null", CONFLICT])
        .unwrap();
    let asked = lab.model.requests()[1].data_text();
    assert!(asked.contains(r#""number":20"#) && !asked.contains(r#""number":21"#));
    let [Finding::Disagreement(found)] = &outcome.proposal.findings[..] else {
        panic!("one disagreement: {:?}", outcome.proposal.findings);
    };
    assert!(found.claims.contains(&pendulum), "it is number 1");
}

#[test]
fn an_output_goes_with_the_claim_and_with_the_source_it_became() {
    let lab = Lab::new();
    let input = lab.text("Das Pendel wiegt ein halbes Kilo.");
    let outcome = lab.propose(&Actor::User, input, &[MASS]).unwrap();
    let record = outcome.records[0];
    let claim = new_claim(&outcome.proposal);
    let made_from = lab
        .test
        .read(|db| model_record(db, record))
        .unwrap()
        .made_from;
    let version: String = lab.test.one("SELECT id FROM source_version", &[]);
    assert_eq!(made_from.len(), 2);
    assert!(made_from.contains(&RemovalTarget::ClaimRevision(lab.revision(claim))));
    assert!(made_from.iter().any(|t| t.id().to_string() == version));
    lab.correct_and_remove_first(claim);
    assert!(lab.is_removed(record));

    let lab = Lab::new();
    let input = lab.text("Das Pendel wiegt fünf Kilo.");
    let wrong = MASS.replace("0.5", "5");
    let outcome = lab.propose(&Actor::User, input, &[&wrong]).unwrap();
    assert_eq!(outcome.proposal.stage, Stage::Rejected);
    let version: String = lab.test.one("SELECT id FROM source_version", &[]);
    lab.remove(version.parse().unwrap());
    assert!(lab.is_removed(outcome.records[0]), "a rejected one too");
}

#[test]
fn the_explanation_goes_with_either_claim_and_the_disagreement_stays() {
    for remove_known in [true, false] {
        let lab = Lab::new();
        let known = integrate(&lab.test, &lab.world, pendulum(lab.page));
        let input = lab.text("Das Pendel wiegt zwei Kilo.");
        let outcome = lab
            .propose(&Actor::User, input, &["null", CONFLICT])
            .unwrap();
        let new = new_claim(&outcome.proposal);
        lab.correct_and_remove_first(if remove_known { known } else { new });
        assert!(lab.is_removed(outcome.records[1]));
        let stored = lab.test.read(|db| open_disagreements(db, None)).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(
            stored[0].reason,
            Reason::Suggested {
                explanation: String::new(),
                record: outcome.records[1]
            }
        );
        let json = disagreement_json(&stored[0]);
        assert_eq!(json["explanation"], Value::Null);
    }
}

/// The second call fails, so nothing is proposed; the first output still repeats the quote.
#[test]
fn an_output_goes_with_a_new_source_also_when_nothing_was_proposed() {
    let lab = Lab::new();
    integrate(&lab.test, &lab.world, cart(&lab.world, lab.page));
    let failed = lab.propose(&Actor::User, lab.text("Das Pendel wiegt viel."), &["null"]);
    assert!(failed.is_err());
    let record: String = lab.test.one("SELECT id FROM model_record", &[]);
    let version: String = lab.test.one(
        "SELECT v.id FROM source_version v JOIN source s ON s.id = v.source_id
         WHERE s.locator = ?1",
        &[&LOCATOR],
    );
    lab.remove(version.parse().unwrap());
    assert!(lab.is_removed(record.parse().unwrap()));
}
