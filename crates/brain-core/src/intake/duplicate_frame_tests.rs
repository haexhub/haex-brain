use crate::error::IntakeError;
use crate::intake::test_helpers_tests::*;
use crate::intake::*;

// Duplicates

#[test]
fn a_claim_that_repeats_an_existing_one_attaches_its_source_as_support() {
    let d = good();
    let known = [existing(&d, 7, true, &[])];
    let proposal = run_with(d, &known);
    assert_eq!(proposal.stage(), Stage::Checked);
    let checked = proposal.checked().unwrap();
    assert_eq!(
        checked.disposition,
        Disposition::AttachSupport { to: claim_id(7) }
    );
    assert_eq!(
        checked.quotes.len(),
        1,
        "the new quote supports the existing claim"
    );
}

#[test]
fn the_same_content_under_another_frame_is_not_a_duplicate() {
    let mut d = good();
    d.frame_independent = false;
    d.frames = vec![FrameLink {
        frame: frame(1),
        basis: FrameBasis::StatedBySource,
    }];
    let other_frame = [existing(&d, 7, false, &[2])];
    assert!(matches!(
        run_with(d.clone(), &other_frame)
            .checked()
            .unwrap()
            .disposition,
        Disposition::NewClaim(_)
    ));
    let same_frame = [existing(&d, 7, false, &[1])];
    assert_eq!(
        run_with(d.clone(), &same_frame)
            .checked()
            .unwrap()
            .disposition,
        Disposition::AttachSupport { to: claim_id(7) }
    );
    let independent = [existing(&d, 7, true, &[])];
    assert!(matches!(
        run_with(d, &independent).checked().unwrap().disposition,
        Disposition::NewClaim(_)
    ));
}

#[test]
fn a_different_claim_is_new() {
    let other = draft(Content::Structured(pendulum(1.0)));
    let known = [existing(&other, 7, true, &[])];
    assert!(matches!(
        run_with(good(), &known).checked().unwrap().disposition,
        Disposition::NewClaim(_)
    ));
}

#[test]
fn the_smallest_id_wins_when_several_claims_match() {
    let d = good();
    let known = [existing(&d, 9, true, &[]), existing(&d, 4, true, &[])];
    assert_eq!(
        run_with(d, &known).checked().unwrap().disposition,
        Disposition::AttachSupport { to: claim_id(4) }
    );
}

// Frames

#[test]
fn a_claim_needs_a_frame_or_a_declaration_that_it_has_none() {
    let mut d = good();
    d.frame_independent = false;
    let proposal = run(d);
    assert_eq!(intake_reason(&proposal), &IntakeError::MissingFrame);
    assert_eq!(rejected_with(&proposal).check, CheckName::Frame);
    assert_eq!(proposal.checks().duplicate, Check::Passed);
    assert_eq!(proposal.checks().frame, Check::Failed);
}

#[test]
fn a_claim_cannot_be_both_frame_independent_and_framed() {
    let mut d = good();
    d.frames = vec![FrameLink {
        frame: frame(1),
        basis: FrameBasis::Inferred,
    }];
    assert_eq!(
        intake_reason(&run(d)),
        &IntakeError::ConflictingFrameDeclaration
    );
}

#[test]
fn a_framed_claim_passes_and_keeps_how_the_frame_was_found() {
    let mut d = good();
    d.frame_independent = false;
    d.frames = vec![FrameLink {
        frame: frame(1),
        basis: FrameBasis::Inferred,
    }];
    let proposal = run(d);
    assert_eq!(proposal.stage(), Stage::Checked);
    assert_eq!(proposal.draft().frames[0].basis, FrameBasis::Inferred);
    let Disposition::NewClaim(claim) = &proposal.checked().unwrap().disposition else {
        panic!("a new claim is expected");
    };
    assert!(!claim.frame_independent);
}

#[test]
fn a_frame_or_origin_named_twice_counts_once_with_the_weaker_basis() {
    let mut d = good();
    d.frame_independent = false;
    let link = |n, basis| FrameLink {
        frame: frame(n),
        basis,
    };
    d.frames = vec![
        link(1, FrameBasis::StatedBySource),
        link(2, FrameBasis::StatedBySource),
        link(1, FrameBasis::Inferred),
        link(2, FrameBasis::StatedBySource),
    ];
    d.derived_from = vec![claim_id(8), claim_id(9), claim_id(8)];
    let proposal = run(d);
    assert_eq!(
        proposal.draft().frames,
        [
            link(1, FrameBasis::Inferred),
            link(2, FrameBasis::StatedBySource)
        ]
    );
    assert_eq!(proposal.draft().derived_from, [claim_id(8), claim_id(9)]);
}
