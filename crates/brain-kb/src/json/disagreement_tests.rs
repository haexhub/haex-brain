use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimKind, ClaimType, Measure, StructuredValue, Value as Claim};
use brain_core::conflict::{detect, ComparedClaim, Rules};
use brain_core::ids::ClaimId;
use brain_core::lang::Vocabulary;
use uuid::Uuid;

use super::*;
use crate::json::fixture::{at, START, START_TEXT};

fn claim(n: u128, kg: f64, scope: &[&str]) -> ComparedClaim {
    let mut value = StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Term("mass".into())),
        Claim::Measure(Measure {
            value: kg,
            unit: "kg".into(),
            uncertainty: None,
        }),
    );
    value.scope = scope.iter().map(|s| Atom::Surface((*s).into())).collect();
    ComparedClaim {
        id: ClaimId::from_uuid(Uuid::from_u128(n)),
        ty: ClaimType::MeasuredValue,
        kind: ClaimKind::Fact,
        value: Some(value),
        frames: Default::default(),
        valid_from: None,
        valid_to: None,
    }
}

fn found(scope: &[&str]) -> Finding {
    let vocabulary = Vocabulary::builtin().unwrap();
    let rules = Rules {
        units: vocabulary.units(),
        confirmed_frames: &Default::default(),
    };
    let (a, b) = (claim(1, 0.5, &[]), claim(2, 0.7, scope));
    detect(&rules, &b, &[a], &[], at(START)).remove(0)
}

#[test]
fn each_settlement_names_its_decision_reason_and_date() {
    let Finding::Disagreement(open) = found(&[]) else {
        panic!("the masses contradict each other");
    };
    let claim = open.claims[0];
    for (decision, expected) in [
        (
            Decision::Trust(claim),
            json!({ "kind": "trust", "claim": claim.to_string() }),
        ),
        (Decision::HoldBoth, json!({ "kind": "hold_both" })),
        (
            Decision::OwnPosition("Beides.".into()),
            json!({ "kind": "own_position", "text": "Beides." }),
        ),
    ] {
        let mut settled = open.clone();
        settled
            .decide(&Actor::User, decision, "geprüft", at(START))
            .unwrap();
        let json = disagreement_json(&settled);
        assert_eq!(json["status"], "decided");
        assert_eq!(json["decision"], expected);
        assert_eq!(json["decision_reason"], "geprüft");
        assert_eq!(json["settled_at"], START_TEXT);
    }
    let mut dismissed = open;
    dismissed.dismiss(&Actor::User, at(START)).unwrap();
    let json = disagreement_json(&dismissed);
    assert_eq!(json["status"], "dismissed_as_false_alarm");
    assert_eq!(json["decision"], Value::Null);
    assert_eq!(json["settled_at"], START_TEXT);
}

#[test]
fn a_scoped_claim_says_what_it_differs_by() {
    let json = finding_json(&found(&["auf dem Mond"]));
    assert_eq!(json["kind"], "scoped");
    assert_eq!(json["differs_by"], "scope");
    assert_eq!(json["reason"], "different_values");
    assert_eq!(json["claims"].as_array().unwrap().len(), 2);
}
