use brain_core::claim::{Atom, ClaimType, Measure, StructuredValue, Value as ClaimValue};
use brain_core::ids::{BlobId, SourceVersionId};
use brain_core::ports::Timestamp;
use brain_core::recheck::{LastVerification, RecheckReason, RecheckState, VerifiedBy};

use super::*;

fn verification() -> LastVerification {
    LastVerification {
        at: Timestamp::from_unix_seconds(1_800_000_000),
        device: "gerät".into(),
        version: SourceVersionId::from_uuid(uuid::Uuid::nil()),
        archive_hash: BlobId::of(b"v1"),
        by: VerifiedBy::Intake,
    }
}

#[test]
fn an_unreachable_source_reads_as_the_last_verification_and_no_longer_reachable() {
    let state = RecheckState::Unreachable {
        last_success: verification(),
        attempted_at: Timestamp::from_unix_seconds(1_900_000_000),
    };
    assert_eq!(
        recheck_text(&state),
        format!(
            "verified on 2027-01-15T08:00:00Z against version {}, original no longer reachable",
            BlobId::of(b"v1")
        )
    );
}

#[test]
fn a_changed_source_names_the_new_version_and_the_last_verification() {
    let state = RecheckState::ToBeRechecked {
        reason: RecheckReason::SourceChanged {
            archive_hash: BlobId::of(b"v2"),
        },
        at: Timestamp::from_unix_seconds(1_900_000_000),
        last_success: verification(),
    };
    let text = recheck_text(&state);
    assert!(text.starts_with("to be rechecked since "), "{text}");
    assert!(text.contains(&format!("source changed to version {}", BlobId::of(b"v2"))));
    assert!(text.contains(&format!("against version {}", BlobId::of(b"v1"))));
}

#[test]
fn a_structured_value_is_shown_with_subject_property_and_unit() {
    let mut value = StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Term("mass".into())),
        ClaimValue::Measure(Measure {
            value: 0.5,
            unit: "kg".into(),
            uncertainty: Some(0.01),
        }),
    );
    assert_eq!(structured(&value), "Pendel / mass: 0.5 kg ± 0.01");

    value.polarity = brain_core::claim::Polarity::Negated;
    value
        .qualifiers
        .push(Atom::Surface("unter üblichen Bedingungen".into()));
    value
        .bound_qualifiers
        .insert(brain_core::lang::BoundRelation::AtLeast);
    value
        .qualification
        .insert(brain_core::lang::HedgeKind::Reported);
    assert_eq!(
        structured(&value),
        "not Pendel / mass: ≥ 0.5 kg ± 0.01 (qualifiers: unter üblichen Bedingungen) (qualification: reported)"
    );
}

#[test]
fn enum_values_use_their_serde_names() {
    assert_eq!(name(&ClaimType::MeasuredValue), "measured_value");
}
