use crate::ports::Timestamp;
use std::collections::BTreeSet;

use super::super::test_helpers_tests::*;
use super::super::{detect, Decision, Difference, Disagreement, Finding, ScopedProposal, Status};
use super::unresolved_touching;
use crate::actor::{AccessLevel, Actor};
use crate::error::ConflictError;

fn open(a: u128, b: u128) -> Disagreement {
    let none = BTreeSet::new();
    let mut found = detect(
        &rules(&none),
        &celsius(a, a as f64),
        &[celsius(b, b as f64)],
        &[],
        at(5),
    );
    disagreement(found.remove(0))
}

fn scoped() -> ScopedProposal {
    let none = BTreeSet::new();
    let (mut a, mut b) = (celsius(1, 100.0), celsius(2, 90.0));
    a.valid_from = Some(at(0));
    b.valid_from = Some(at(9));
    match detect(&rules(&none), &a, &[b], &[], at(5)).remove(0) {
        Finding::Scoped(proposal) => proposal,
        other => panic!("expected a scoped proposal, got {other:?}"),
    }
}

#[test]
fn every_kind_of_decision_is_stored_with_reason_and_date() {
    for decision in [
        Decision::Trust(id(2)),
        Decision::HoldBoth,
        Decision::OwnPosition("it depends on the pressure".into()),
    ] {
        let mut dispute = open(1, 2);
        assert_eq!(dispute.status, Status::Open);
        dispute
            .decide(&Actor::User, decision.clone(), "newer measurement", at(7))
            .unwrap();
        assert_eq!(
            dispute.status,
            Status::Decided {
                decision,
                reason: "newer measurement".into(),
                at: at(7),
            }
        );
        assert_eq!(dispute.claims, [id(1), id(2)]);
    }
}

#[test]
fn only_the_user_settles_a_disagreement() {
    let agent = Actor::agent("helper", AccessLevel::ReadPropose).unwrap();
    let mut dispute = open(1, 2);
    let before = dispute.clone();
    assert_eq!(
        dispute.decide(&agent, Decision::HoldBoth, "why", at(7)),
        Err(ConflictError::NotPermitted)
    );
    assert_eq!(
        dispute.dismiss(&agent, at(7)),
        Err(ConflictError::NotPermitted)
    );
    assert_eq!(dispute, before);
    assert_eq!(
        scoped().overrule(&agent, at(7)),
        Err(ConflictError::NotPermitted)
    );
}

#[test]
fn an_incomplete_decision_changes_nothing() {
    let mut dispute = open(1, 2);
    let mut decide = |decision, reason| dispute.decide(&Actor::User, decision, reason, at(7));
    assert_eq!(
        decide(Decision::Trust(id(3)), "why"),
        Err(ConflictError::ClaimNotInvolved(id(3)))
    );
    assert_eq!(
        decide(Decision::HoldBoth, " "),
        Err(ConflictError::MissingReason)
    );
    assert_eq!(
        decide(Decision::OwnPosition(" ".into()), "why"),
        Err(ConflictError::EmptyPosition)
    );
    assert_eq!(dispute.status, Status::Open);
}

#[test]
fn a_correction_replaces_the_settlement_and_comes_after_it() {
    let mut dispute = open(1, 2);
    dispute.dismiss(&Actor::User, at(7)).unwrap();
    assert_eq!(dispute.status, Status::DismissedAsFalseAlarm { at: at(7) });

    dispute
        .decide(&Actor::User, Decision::HoldBoth, "new evidence", at(9))
        .unwrap();
    assert_eq!(
        dispute.status,
        Status::Decided {
            decision: Decision::HoldBoth,
            reason: "new evidence".into(),
            at: at(9),
        }
    );

    // A clock that is behind must not leave the corrected settlement in force.
    dispute.dismiss(&Actor::User, at(3)).unwrap();
    let after = Timestamp::from_unix_seconds(at(9).unix_seconds() + 1);
    assert_eq!(dispute.status, Status::DismissedAsFalseAlarm { at: after });
}

#[test]
fn an_open_disagreement_comes_back_whenever_one_of_its_claims_is_touched() {
    let mut settled = open(1, 3);
    settled
        .decide(&Actor::User, Decision::HoldBoth, "why", at(7))
        .unwrap();
    let all = [open(1, 2), settled, open(4, 5)];
    let touching = |claims: &[u128]| -> Vec<_> {
        let touched = claims.iter().map(|n| id(*n)).collect();
        unresolved_touching(&all, &touched)
            .into_iter()
            .map(|d| d.claims)
            .collect()
    };
    assert_eq!(touching(&[1]), [[id(1), id(2)]]);
    assert_eq!(touching(&[2, 9]), [[id(1), id(2)]]);
    assert_eq!(touching(&[2, 5]).len(), 2);
    assert_eq!(touching(&[3]).len(), 0);
}

#[test]
fn the_user_can_turn_a_scoped_proposal_into_a_disagreement() {
    let proposal = scoped();
    assert_eq!(proposal.by, Difference::Time);
    let dispute = proposal.overrule(&Actor::User, at(7)).unwrap();
    assert_eq!(dispute.claims, [id(1), id(2)]);
    assert_eq!(dispute.status, Status::Open);
    assert_eq!(dispute.detected_at, at(7));
    assert_eq!(dispute.id, open(1, 2).id);
}
