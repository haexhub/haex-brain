use uuid::Uuid;

use crate::actor::{AccessLevel, Actor};
use crate::claim::{ClaimClass, ClaimKind, ClaimType, FactRelease};
use crate::error::{ClaimKindError, IntakeError};
use crate::ids::ModelIdentityId;
use crate::intake::test_helpers_tests::*;
use crate::intake::*;

// Release by the user

#[test]
fn the_user_can_release_a_claim_that_failed_its_check_and_it_is_marked() {
    let mut d = draft(Content::Structured(pendulum(0.6)));
    d.release = FactRelease::UserReleased;
    let proposal = run(d);
    assert_eq!(proposal.stage(), Stage::Checked);
    assert_eq!(proposal.checks().validation, Check::UserReleased);
    let checked = proposal.checked().unwrap();
    let Disposition::NewClaim(claim) = &checked.disposition else {
        panic!("a new claim is expected");
    };
    assert_eq!(claim.kind, ClaimKind::Fact);
    assert_eq!(claim.fact_release, FactRelease::UserReleased);
    assert!(
        !checked.released_over.is_empty() && !checked.released_over[0].is_empty(),
        "the failed check stays on record"
    );
    assert_eq!(
        checked.quotes.len(),
        1,
        "the verified quote is still attached"
    );
}

#[test]
fn a_release_over_a_passing_check_is_not_marked_as_released() {
    let mut d = good();
    d.release = FactRelease::UserReleased;
    let proposal = run(d);
    let Disposition::NewClaim(claim) = &proposal.checked().unwrap().disposition else {
        panic!("a new claim is expected");
    };
    assert_eq!(claim.fact_release, FactRelease::None);
    assert_eq!(proposal.checks().validation, Check::Passed);
}

#[test]
fn nobody_but_the_user_can_release() {
    let actors = [
        Actor::Assistant {
            model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(5)),
        },
        Actor::agent("helper", AccessLevel::ReadPropose).unwrap(),
    ];
    for actor in actors {
        let mut d = draft(Content::Structured(pendulum(0.6)));
        d.release = FactRelease::UserReleased;
        d.actor = actor;
        assert_eq!(intake_reason(&run(d)), &IntakeError::ReleaseNotPermitted);
    }
}

#[test]
fn a_release_cannot_turn_an_assessment_or_an_opinion_into_a_fact() {
    for ty in [ClaimType::Assessment, ClaimType::Opinion] {
        let mut d = draft(Content::FreeText("Das ist gut.".into()));
        d.ty = ty;
        d.release = FactRelease::UserReleased;
        assert_eq!(
            intake_reason(&run(d)),
            &IntakeError::ClaimKind(ClaimKindError::PositionTypeAsFact(ty))
        );
    }
}

#[test]
fn a_release_does_not_excuse_a_quote_that_is_not_in_the_source() {
    let mut d = good();
    d.release = FactRelease::UserReleased;
    d.quotes = vec![quote("Erfunden")];
    assert_eq!(rejected_with(&run(d)).check, CheckName::Quote);
}

// Free text

#[test]
fn free_text_is_a_position_unless_the_user_releases_it() {
    let text = "Das Pendel wird ausgelenkt.";
    let proposal = run(draft(Content::FreeText(text.into())));
    assert_eq!(proposal.stage(), Stage::Checked);
    assert_eq!(proposal.checks().validation, Check::NotApplicable);
    let Disposition::NewClaim(claim) = &proposal.checked().unwrap().disposition else {
        panic!("a new claim is expected");
    };
    assert_eq!(
        (claim.class, claim.kind),
        (ClaimClass::FreeText, ClaimKind::Position)
    );

    let mut d = draft(Content::FreeText(text.into()));
    d.release = FactRelease::UserReleased;
    let proposal = run(d);
    let Disposition::NewClaim(claim) = &proposal.checked().unwrap().disposition else {
        panic!("a new claim is expected");
    };
    assert_eq!(
        (claim.kind, claim.fact_release),
        (ClaimKind::Fact, FactRelease::UserReleased)
    );
    assert_eq!(proposal.checks().validation, Check::UserReleased);
}

#[test]
fn free_text_needs_text() {
    assert_eq!(
        intake_reason(&run(draft(Content::FreeText("  ".into())))),
        &IntakeError::EmptyContent
    );
}
