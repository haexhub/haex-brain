//! Free-text positions need their attribution before integration (FR-054, FR-060), a release of
//! an existing claim is not lost (FR-058), and a hyphen reading that matched the archive is the
//! one the validators read.

use crate::actor::Actor;
use crate::claim::{
    Atom, ClaimType, FactRelease, Measure, PartialDate, Position, StructuredValue, Value,
};
use crate::error::IntakeError;
use crate::intake::test_helpers_tests::*;
use crate::intake::*;

const TEXT: &str = "Das Pendel wird ausgelenkt.";

fn free_text(ty: ClaimType) -> Draft {
    let mut d = draft(Content::FreeText(TEXT.into()));
    d.ty = ty;
    d
}

fn position(date: Option<i32>) -> Position {
    Position {
        holder: "Institut".into(),
        given_on: date.map(|year| PartialDate {
            year,
            month: None,
            day: None,
        }),
    }
}

#[test]
fn an_incomplete_free_text_position_is_checked_but_not_integrated() {
    for ty in [ClaimType::Opinion, ClaimType::Assessment] {
        let mut proposal = run(free_text(ty));
        assert_eq!(proposal.stage(), Stage::Checked, "{ty:?} may be incomplete");
        assert_eq!(
            proposal.integrate(&Actor::User, now()).unwrap_err(),
            IntakeError::MissingPositionHolder
        );
        assert_eq!(proposal.stage(), Stage::Checked);
    }
    let mut blank = free_text(ClaimType::Opinion);
    blank.position = Some(Position {
        holder: "  ".into(),
        given_on: None,
    });
    assert_eq!(
        run(blank).integrate(&Actor::User, now()).unwrap_err(),
        IntakeError::MissingPositionHolder
    );
}

#[test]
fn a_free_text_opinion_with_a_holder_is_integrated_without_a_date() {
    let mut d = free_text(ClaimType::Opinion);
    d.position = Some(position(None));
    let mut proposal = run(d);
    proposal.integrate(&Actor::User, now()).unwrap();
    assert_eq!(proposal.stage(), Stage::Integrated);
}

#[test]
fn a_free_text_assessment_also_needs_the_date_it_was_given() {
    let mut d = free_text(ClaimType::Assessment);
    d.position = Some(position(None));
    assert_eq!(
        run(d).integrate(&Actor::User, now()).unwrap_err(),
        IntakeError::MissingPositionDate
    );
    let mut d = free_text(ClaimType::Assessment);
    d.position = Some(position(Some(2026)));
    let mut proposal = run(d);
    proposal.integrate(&Actor::User, now()).unwrap();
    assert_eq!(proposal.stage(), Stage::Integrated);
}

#[test]
fn a_free_text_claim_of_a_verifiable_type_without_release_is_a_position_that_needs_a_holder() {
    let mut proposal = run(free_text(ClaimType::Event));
    assert_eq!(
        proposal.integrate(&Actor::User, now()).unwrap_err(),
        IntakeError::MissingPositionHolder
    );
    let mut released = free_text(ClaimType::Event);
    released.release = FactRelease::UserReleased;
    let mut proposal = run(released);
    proposal.integrate(&Actor::User, now()).unwrap();
    assert_eq!(proposal.stage(), Stage::Integrated);
}

#[test]
fn a_release_is_not_lost_when_the_claim_already_exists() {
    let first = free_text(ClaimType::Event);
    let stored = [existing(&first, 7, true, &[])];
    let repeated = run_with(first.clone(), &stored);
    assert_eq!(
        repeated.checked().unwrap().disposition,
        Disposition::AttachSupport { to: claim_id(7) },
        "without a release the quotes only support the existing claim"
    );
    let mut released = first;
    released.release = FactRelease::UserReleased;
    let mut proposal = run_with(released, &stored);
    assert_eq!(proposal.stage(), Stage::Checked);
    assert_eq!(proposal.checks().validation, Check::UserReleased);
    assert_eq!(
        proposal.checked().unwrap().disposition,
        Disposition::ReleaseExisting { to: claim_id(7) }
    );
    proposal.integrate(&Actor::User, now()).unwrap();
    assert_eq!(proposal.stage(), Stage::Integrated);
}

#[test]
fn the_same_free_text_of_another_holder_is_a_position_of_its_own() {
    let held_by = |holder: &str| {
        let mut d = free_text(ClaimType::Opinion);
        d.position = Some(Position {
            holder: holder.into(),
            given_on: None,
        });
        d
    };
    let stored = [existing(&held_by("Anna"), 7, true, &[])];
    let disposition = |d: Draft| run_with(d, &stored).checked().unwrap().disposition.clone();
    assert_eq!(
        disposition(held_by("Anna")),
        Disposition::AttachSupport { to: claim_id(7) }
    );
    assert!(matches!(
        disposition(held_by("Ben")),
        Disposition::NewClaim(_)
    ));
}

#[test]
fn a_hyphen_reading_that_matched_the_archive_is_read_by_the_validator() {
    let archive = "The closed-\nform rate is 5 m/s.";
    let material = [SourceMaterial {
        version: version(1),
        extraction: extraction(1),
        text: archive,
        language: "en",
        origin: SourceOrigin::External,
    }];
    let claim = StructuredValue::new(
        Atom::Surface("closed-form rate".into()),
        None,
        Value::Measure(Measure {
            value: 5.0,
            unit: "m/s".into(),
            uncertainty: None,
        }),
    );
    let mut d = draft(Content::Structured(claim));
    d.quotes = vec![QuoteDraft {
        source_version: version(1),
        source_extraction: extraction(1),
        text: "The closed-form rate is 5 m/s.".into(),
        language: "en".into(),
    }];
    let proposal = intake(&context(&material, &[]), d);
    assert_eq!(
        proposal.stage(),
        Stage::Checked,
        "{:?}",
        proposal.rejection()
    );
    assert_eq!(proposal.checks().validation, Check::Passed);
    let checked = proposal.checked().unwrap();
    assert_eq!(checked.quotes[0].verified.exact_text(), archive);
}
