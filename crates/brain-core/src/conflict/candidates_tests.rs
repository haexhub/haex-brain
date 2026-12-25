use std::collections::BTreeSet;

use super::super::test_helpers_tests::*;
use super::super::{Certainty, Detector, Finding, Reason};
use super::{settle, Candidate};
use crate::claim::{ClaimType, Value};

fn candidate() -> Candidate {
    Candidate {
        claims: [id(1), id(2)],
        explanation: "both speak about the same temperature".into(),
    }
}

#[test]
fn a_suggested_conflict_code_cannot_prove_stays_possible() {
    let none = BTreeSet::new();
    let text = free_text(2, ClaimType::MeasuredValue);
    let found = settle(
        &rules(&none),
        &candidate(),
        &celsius(1, 100.0),
        &text,
        at(5),
    )
    .unwrap();
    let found = disagreement(found);
    assert_eq!(found.certainty, Certainty::Possible);
    assert_eq!(found.detector, Detector::CandidateModel);
    assert_eq!(
        found.reason,
        Reason::Suggested("both speak about the same temperature".into())
    );
    assert_eq!(found.detected_at, at(5));
}

#[test]
fn a_suggestion_about_agreeing_facts_is_not_confirmed() {
    let none = BTreeSet::new();
    let same = boiling(2, measure(373.15, "K"));
    let found = settle(
        &rules(&none),
        &candidate(),
        &celsius(1, 100.0),
        &same,
        at(5),
    )
    .unwrap();
    assert_eq!(disagreement(found).certainty, Certainty::Possible);
}

#[test]
fn a_suggested_conflict_that_code_proves_is_confirmed_by_the_rule() {
    let none = BTreeSet::new();
    let found = settle(
        &rules(&none),
        &candidate(),
        &celsius(1, 100.0),
        &celsius(2, 90.0),
        at(5),
    )
    .unwrap();
    let found = disagreement(found);
    assert_eq!(found.certainty, Certainty::Confirmed);
    assert_eq!(found.detector, Detector::StructuredRule);
}

#[test]
fn a_suggestion_does_not_override_a_difference_of_period() {
    let none = BTreeSet::new();
    let (mut a, mut b) = (celsius(1, 100.0), celsius(2, 90.0));
    a.valid_from = Some(at(0));
    b.valid_from = Some(at(9));
    let found = settle(&rules(&none), &candidate(), &a, &b, at(5)).unwrap();
    assert!(matches!(found, Finding::Scoped(_)));
}

#[test]
fn opinions_and_assessments_never_ask_for_a_decision() {
    let none = BTreeSet::new();
    for ty in [ClaimType::Opinion, ClaimType::Assessment] {
        let position = free_text(2, ty);
        let fact = celsius(1, 100.0);
        assert_eq!(
            settle(&rules(&none), &candidate(), &fact, &position, at(5)),
            None
        );
        let other = free_text(1, ty);
        assert_eq!(
            settle(&rules(&none), &candidate(), &other, &position, at(5)),
            None
        );
    }
}

#[test]
fn a_suggestion_needs_a_fact_on_one_side_and_its_own_two_claims() {
    let none = BTreeSet::new();
    let (a, b) = (
        free_text(1, ClaimType::Event),
        free_text(2, ClaimType::Event),
    );
    assert_eq!(settle(&rules(&none), &candidate(), &a, &b, at(5)), None);
    let stranger = boiling(3, Value::Text("hoch".into()));
    assert_eq!(
        settle(
            &rules(&none),
            &candidate(),
            &celsius(1, 100.0),
            &stranger,
            at(5)
        ),
        None
    );
}
