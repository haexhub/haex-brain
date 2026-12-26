//! The contradiction stage of intake (T080, FR-014, FR-015, FR-018, FR-059).

use std::collections::BTreeSet;

use super::test_helpers_tests::*;
use crate::actor::{AccessLevel, Actor};
use crate::claim::{Claim, ClaimKind, ClaimStatus, ClaimType, EvidenceStatus, Position};
use crate::conflict::{Candidate, Certainty, ComparedClaim, Difference, Finding};
use crate::intake::{
    intake, Check, Content, Context, Disposition, Draft, FrameBasis, FrameLink, Proposal,
    SourceOrigin, Stage,
};

/// The mass of the pendulum as a claim of the wiki.
fn known(id: u128, mass: f64, frames: &[u128]) -> ComparedClaim {
    ComparedClaim {
        id: claim_id(id),
        ty: ClaimType::MeasuredValue,
        kind: ClaimKind::Fact,
        value: Some(pendulum(mass)),
        frames: frames.iter().map(|f| frame(*f)).collect(),
        valid_from: None,
        valid_to: None,
    }
}

fn check(draft: Draft, compared: &[ComparedClaim], confirmed: &[u128]) -> Proposal {
    let sources = [source(1, SourceOrigin::External)];
    let confirmed: BTreeSet<_> = confirmed.iter().map(|f| frame(*f)).collect();
    let ctx = Context {
        compared,
        confirmed_frames: &confirmed,
        ..context(&sources, &[])
    };
    intake(&ctx, draft)
}

fn in_frame(n: u128) -> Draft {
    let mut draft = good();
    draft.frame_independent = false;
    draft.frames = vec![FrameLink {
        frame: frame(n),
        basis: FrameBasis::StatedBySource,
    }];
    draft
}

fn integrated(mut proposal: Proposal) -> Claim {
    match &proposal.integrate(&Actor::User, now()).unwrap().disposition {
        Disposition::NewClaim(claim) => (**claim).clone(),
        other => panic!("no new claim: {other:?}"),
    }
}

#[test]
fn a_contradicting_claim_is_integrated_as_disagreeing_and_contested() {
    let proposal = check(good(), &[known(1, 0.7, &[]), known(2, 0.5, &[])], &[]);
    assert_eq!(proposal.stage(), Stage::Checked);
    assert_eq!(proposal.checks().contradiction, Check::Raised);
    let [Finding::Disagreement(found)] = proposal.checked().unwrap().findings.as_slice() else {
        panic!("one disagreement: {:?}", proposal.checked());
    };
    assert_eq!(found.claims, [claim_id(1), claim_id(100)]);
    assert_eq!(found.detected_at, now());
    let claim = integrated(proposal);
    assert_eq!(claim.status, ClaimStatus::Disagreeing);
    assert_eq!(claim.evidence_status, Some(EvidenceStatus::Contested));
}

#[test]
fn a_claim_without_a_contradiction_passes_and_is_integrated() {
    let proposal = check(good(), &[known(1, 0.5, &[])], &[]);
    assert_eq!(proposal.checks().contradiction, Check::Passed);
    let claim = integrated(proposal);
    assert_eq!(claim.status, ClaimStatus::Integrated);
    assert_eq!(claim.evidence_status, Some(EvidenceStatus::SingleSource));
}

#[test]
fn a_claim_in_another_confirmed_frame_is_a_scoped_claim_and_not_disagreeing() {
    let proposal = check(in_frame(8), &[known(1, 0.7, &[7])], &[7, 8]);
    assert_eq!(proposal.checks().contradiction, Check::Raised);
    let [Finding::Scoped(scoped)] = proposal.checked().unwrap().findings.as_slice() else {
        panic!("one scoped claim: {:?}", proposal.checked());
    };
    assert_eq!(scoped.by, Difference::Frame);
    assert_eq!(integrated(proposal).status, ClaimStatus::Integrated);
}

#[test]
fn a_frame_nobody_confirmed_does_not_hide_the_contradiction() {
    let proposal = check(in_frame(8), &[known(1, 0.7, &[7])], &[7]);
    assert!(matches!(
        proposal.checked().unwrap().findings.as_slice(),
        [Finding::Disagreement(_)]
    ));
}

#[test]
fn free_text_and_a_repeat_are_not_compared() {
    let mut text = draft(Content::FreeText("Das Pendel wiegt 0,5 kg.".into()));
    text.quotes = vec![quote(QUOTE)];
    let proposal = check(text, &[known(1, 0.7, &[])], &[]);
    assert_eq!(proposal.checks().contradiction, Check::NotApplicable);

    let repeat = run_with(good(), &[existing(&good(), 1, true, &[])]);
    assert_eq!(repeat.checks().contradiction, Check::NotApplicable);
    assert!(repeat.checked().unwrap().findings.is_empty());
}

#[test]
fn free_text_a_model_suspects_is_possibly_contested() {
    let mut text = draft(Content::FreeText("Das Pendel wiegt 0,5 kg.".into()));
    text.quotes = vec![quote(QUOTE)];
    text.position = Some(Position {
        holder: "Müller".into(),
        given_on: None,
    });
    let candidates = [Candidate {
        claims: [text.claim_id, claim_id(1)],
        explanation: "zwei Massen".into(),
        record: uuid::Uuid::from_u128(9),
    }];
    let sources = [source(1, SourceOrigin::External)];
    let compared = [known(1, 0.7, &[]), known(2, 0.9, &[])];
    let ctx = Context {
        compared: &compared,
        candidates: &candidates,
        ..context(&sources, &[])
    };
    let proposal = intake(&ctx, text);
    assert_eq!(proposal.checks().contradiction, Check::Raised);
    let [Finding::Disagreement(found)] = proposal.checked().unwrap().findings.as_slice() else {
        panic!("only the suspected one: {:?}", proposal.checked());
    };
    assert_eq!(found.certainty, Certainty::Possible);
    assert_eq!(integrated(proposal).status, ClaimStatus::Disagreeing);
}

#[test]
fn a_rejected_proposal_was_not_compared() {
    let mut draft = good();
    draft.frame_independent = false;
    let proposal = check(draft, &[known(1, 0.7, &[])], &[]);
    assert_eq!(proposal.stage(), Stage::Rejected);
    assert_eq!(proposal.checks().contradiction, Check::NotRun);
}

#[test]
fn an_agents_contradicting_proposal_is_reported_but_stays_checked() {
    let mut draft = good();
    draft.actor = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    let actor = draft.actor.clone();
    let mut proposal = check(draft, &[known(1, 0.7, &[])], &[]);
    assert_eq!(proposal.checks().contradiction, Check::Raised);
    assert!(proposal.integrate(&actor, now()).is_err());
    assert_eq!(proposal.stage(), Stage::Checked);
}
