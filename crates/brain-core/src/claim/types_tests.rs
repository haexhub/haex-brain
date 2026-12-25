use super::*;
use crate::error::ClaimKindError;
use crate::ids::{new_id, ClaimId, PageId};

fn claim(
    class: ClaimClass,
    ty: ClaimType,
    kind: ClaimKind,
    release: FactRelease,
) -> Result<Claim, ClaimKindError> {
    Claim::new(
        ClaimId::new_random(),
        PageId::from_uuid(new_id()),
        class,
        ty,
        kind,
        release,
    )
}

#[test]
fn claim_types_round_trip_through_their_data_model_names() {
    let names = [
        "definition",
        "formula",
        "measured_value",
        "event",
        "software_behaviour",
        "procedure",
        "assessment",
        "opinion",
    ];
    assert_eq!(ClaimType::ALL.len(), names.len());
    for (ty, name) in ClaimType::ALL.iter().zip(names) {
        assert_eq!(ty.as_str(), name);
        assert_eq!(ClaimType::parse(name), Some(*ty));
        let json = serde_json::to_string(ty).unwrap();
        assert_eq!(json, format!("\"{name}\""));
    }
    assert_eq!(ClaimType::parse("rumour"), None);
}

#[test]
fn only_assessments_and_opinions_are_position_types() {
    for ty in ClaimType::ALL {
        let expected = matches!(ty, ClaimType::Assessment | ClaimType::Opinion);
        assert_eq!(ty.is_position_type(), expected, "{ty:?}");
    }
}

#[test]
fn a_structured_claim_of_a_verifiable_type_may_be_a_fact() {
    let claim = claim(
        ClaimClass::Structured,
        ClaimType::MeasuredValue,
        ClaimKind::Fact,
        FactRelease::None,
    )
    .unwrap();
    assert_eq!(claim.kind, ClaimKind::Fact);
    assert_eq!(claim.status, ClaimStatus::Proposed);
    assert!(!claim.recheck);
    assert!(!claim.frame_independent);
}

#[test]
fn a_free_text_claim_is_a_fact_only_when_the_user_released_it() {
    let error = claim(
        ClaimClass::FreeText,
        ClaimType::Event,
        ClaimKind::Fact,
        FactRelease::None,
    )
    .unwrap_err();
    assert_eq!(error, ClaimKindError::FactNeedsStructureOrRelease);

    claim(
        ClaimClass::FreeText,
        ClaimType::Event,
        ClaimKind::Fact,
        FactRelease::UserReleased,
    )
    .unwrap();
}

#[test]
fn an_assessment_or_opinion_is_never_a_fact_not_even_when_released() {
    for ty in [ClaimType::Assessment, ClaimType::Opinion] {
        for class in [ClaimClass::Structured, ClaimClass::FreeText] {
            for release in [FactRelease::None, FactRelease::UserReleased] {
                let error = claim(class, ty, ClaimKind::Fact, release).unwrap_err();
                assert_eq!(error, ClaimKindError::PositionTypeAsFact(ty));
            }
        }
    }
}

#[test]
fn a_position_is_always_allowed_and_a_release_of_a_position_type_is_refused() {
    claim(
        ClaimClass::FreeText,
        ClaimType::Opinion,
        ClaimKind::Position,
        FactRelease::None,
    )
    .unwrap();
    let error = claim(
        ClaimClass::Structured,
        ClaimType::Assessment,
        ClaimKind::Position,
        FactRelease::UserReleased,
    )
    .unwrap_err();
    assert_eq!(
        error,
        ClaimKindError::PositionTypeAsFact(ClaimType::Assessment)
    );
}

#[test]
fn the_kind_a_claim_gets_follows_class_type_and_release() {
    use ClaimClass::*;
    use ClaimType::*;
    assert_eq!(
        ClaimKind::determine(Structured, MeasuredValue, FactRelease::None),
        Ok(ClaimKind::Fact)
    );
    assert_eq!(
        ClaimKind::determine(FreeText, MeasuredValue, FactRelease::None),
        Ok(ClaimKind::Position)
    );
    assert_eq!(
        ClaimKind::determine(FreeText, MeasuredValue, FactRelease::UserReleased),
        Ok(ClaimKind::Fact)
    );
    assert_eq!(
        ClaimKind::determine(Structured, Opinion, FactRelease::None),
        Ok(ClaimKind::Position)
    );
    assert_eq!(
        ClaimKind::determine(Structured, Opinion, FactRelease::UserReleased),
        Err(ClaimKindError::PositionTypeAsFact(Opinion))
    );
}

#[test]
fn evidence_status_exists_for_facts_only() {
    let mut claim = claim(
        ClaimClass::FreeText,
        ClaimType::Opinion,
        ClaimKind::Position,
        FactRelease::None,
    )
    .unwrap();
    assert_eq!(claim.evidence_status, None);
    assert!(claim
        .set_evidence_status(EvidenceStatus::Corroborated)
        .is_err());

    let mut fact = self::claim(
        ClaimClass::Structured,
        ClaimType::Formula,
        ClaimKind::Fact,
        FactRelease::None,
    )
    .unwrap();
    assert_eq!(fact.evidence_status, Some(EvidenceStatus::SingleSource));
    fact.set_evidence_status(EvidenceStatus::Corroborated)
        .unwrap();
    assert_eq!(fact.evidence_status, Some(EvidenceStatus::Corroborated));
}

fn live(kind: ClaimKind, ty: ClaimType) -> Claim {
    let mut claim = claim(ClaimClass::Structured, ty, kind, FactRelease::None).unwrap();
    claim.status = ClaimStatus::Integrated;
    claim
}

#[test]
fn a_disputed_fact_is_contested_until_it_is_settled() {
    let mut fact = live(ClaimKind::Fact, ClaimType::Formula);
    fact.dispute();
    assert_eq!(fact.status, ClaimStatus::Disagreeing);
    assert_eq!(fact.evidence_status, Some(EvidenceStatus::Contested));
    fact.settle(EvidenceStatus::Corroborated);
    assert_eq!(fact.status, ClaimStatus::Integrated);
    assert_eq!(fact.evidence_status, Some(EvidenceStatus::Corroborated));
}

#[test]
fn a_disputed_position_gets_no_evidence_status() {
    let mut position = live(ClaimKind::Position, ClaimType::Opinion);
    position.dispute();
    assert_eq!(position.status, ClaimStatus::Disagreeing);
    position.settle(EvidenceStatus::SingleSource);
    assert_eq!(position.status, ClaimStatus::Integrated);
    assert_eq!(position.evidence_status, None);
}

#[test]
fn a_disagreement_neither_revives_a_retired_claim_nor_hides_that_it_was_superseded() {
    let mut fact = live(ClaimKind::Fact, ClaimType::Formula);
    fact.status = ClaimStatus::Retired;
    fact.evidence_status = Some(EvidenceStatus::Superseded);
    for change in [Claim::dispute, |claim: &mut Claim| {
        claim.settle(EvidenceStatus::SingleSource)
    }] {
        change(&mut fact);
        assert_eq!(fact.status, ClaimStatus::Retired);
        assert_eq!(fact.evidence_status, Some(EvidenceStatus::Superseded));
    }
}
