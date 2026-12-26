use std::collections::BTreeSet;

use super::super::test_helpers_tests::*;
use super::super::{Candidate, Certainty, Finding};
use super::{detect, detect_unknown, false_alarms_per_hundred};
use crate::actor::Actor;
use crate::claim::{Atom, ClaimType};
use crate::ids::DisagreementId;

#[test]
fn a_new_claim_is_checked_against_every_existing_one() {
    let none = BTreeSet::new();
    let existing = [
        celsius(3, 80.0),
        celsius(1, 90.0),
        celsius(2, 100.0),
        free_text(4, ClaimType::Event),
    ];
    let suggestion = Candidate {
        claims: [id(4), id(9)],
        explanation: "same event".into(),
        record: uuid::Uuid::from_u128(9),
    };
    let found: Vec<_> = detect(
        &rules(&none),
        &celsius(9, 100.0),
        &existing,
        &[suggestion],
        at(5),
    )
    .into_iter()
    .map(disagreement)
    .collect();
    let pairs: Vec<_> = found.iter().map(|d| (d.claims, d.certainty)).collect();
    assert_eq!(
        pairs,
        [
            ([id(1), id(9)], Certainty::Confirmed),
            ([id(3), id(9)], Certainty::Confirmed),
            ([id(4), id(9)], Certainty::Possible),
        ]
    );
}

#[test]
fn a_claim_is_not_compared_with_itself() {
    let none = BTreeSet::new();
    let found = detect(
        &rules(&none),
        &celsius(1, 100.0),
        &[celsius(1, 90.0)],
        &[],
        at(5),
    );
    assert_eq!(found, []);
}

#[test]
fn a_fact_inside_an_opinion_heavy_topic_is_still_checked() {
    let none = BTreeSet::new();
    let existing = [
        free_text(1, ClaimType::Opinion),
        free_text(2, ClaimType::Opinion),
        celsius(3, 90.0),
    ];
    let found = detect(&rules(&none), &celsius(9, 100.0), &existing, &[], at(5));
    assert_eq!(found.len(), 1);
    assert!(matches!(&found[0], Finding::Disagreement(d) if d.claims == [id(3), id(9)]));
}

#[test]
fn two_devices_give_the_same_disagreement_the_same_id() {
    let none = BTreeSet::new();
    let one = detect(
        &rules(&none),
        &celsius(1, 1.0),
        &[celsius(2, 2.0)],
        &[],
        at(5),
    );
    let two = detect(
        &rules(&none),
        &celsius(2, 2.0),
        &[celsius(1, 1.0)],
        &[],
        at(6),
    );
    let ids: Vec<_> = one
        .into_iter()
        .chain(two)
        .map(|f| disagreement(f).id)
        .collect();
    assert_eq!(ids[0], ids[1]);
}

#[test]
fn false_alarms_are_the_dismissed_ones_per_hundred_new_claims() {
    let none = BTreeSet::new();
    let mut all: Vec<_> = detect(
        &rules(&none),
        &celsius(9, 100.0),
        &[celsius(1, 1.0), celsius(2, 2.0), celsius(3, 3.0)],
        &[],
        at(5),
    )
    .into_iter()
    .map(disagreement)
    .collect();
    all[0].dismiss(&Actor::User, at(6)).unwrap();
    assert_eq!(false_alarms_per_hundred(&all, 50), Some(2.0));
    assert_eq!(false_alarms_per_hundred(&all, 0), None);
}

#[test]
fn all_claims_are_compared_with_each_other_and_known_disagreements_are_left_out() {
    let none = BTreeSet::new();
    let claims = [
        celsius(1, 90.0),
        celsius(2, 100.0),
        celsius(3, 90.0),
        free_text(4, ClaimType::Event),
        edit(celsius(5, 50.0), |value| {
            value.subject = Atom::Surface("Ethanol".into())
        }),
        edit(celsius(6, 70.0), |value| value.property = None),
    ];
    let pairs = |known: &BTreeSet<_>| -> Vec<_> {
        detect_unknown(&rules(&none), &claims, known, at(5))
            .iter()
            .map(|found| found.claims)
            .collect()
    };
    assert_eq!(
        pairs(&BTreeSet::new()),
        [[id(1), id(2)], [id(2), id(3)]],
        "neither equal values nor another subject or question"
    );
    let known = BTreeSet::from([DisagreementId::between(id(2), id(1))]);
    assert_eq!(pairs(&known), [[id(2), id(3)]]);
}
