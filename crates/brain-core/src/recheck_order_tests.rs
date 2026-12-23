//! Checks of one quote made within one second count in the order they were recorded (T141m).

use uuid::Uuid;

use super::*;
use crate::ids::{BlobId, ExtractionFingerprint, SourceExtractionId, SourceId, SourceVersionId};
use crate::ports::Timestamp;

const ORIGINAL: &[u8] = b"%PDF original bytes";
const CHANGED: &[u8] = b"%PDF changed bytes";

/// The fixed clock: every check of these tests is made in this second.
fn now() -> Timestamp {
    Timestamp::from_unix_seconds(1_765_000_000)
}

fn source() -> SourceId {
    SourceId::from_uuid(Uuid::from_u128(7))
}

fn extraction(archive: &[u8]) -> SourceExtractionId {
    let version = SourceVersionId::derive(&source(), &BlobId::of(archive));
    let fingerprint =
        ExtractionFingerprint::new(BlobId::of(b"text"), "pdf/1", "quote-normalize/1").unwrap();
    SourceExtractionId::derive(&version, None, &fingerprint)
}

fn quote() -> QuoteRecord {
    QuoteRecord {
        source: source(),
        archive_hash: BlobId::of(ORIGINAL),
        extraction: extraction(ORIGINAL),
        verified_at: now(),
        verified_on_device: "zeta".into(),
    }
}

fn verified() -> CheckResult {
    CheckResult::Verified {
        extraction: extraction(ORIGINAL),
    }
}

fn full_copy() -> CheckResult {
    CheckResult::VerifiedAgainstFullCopy {
        extraction: extraction(ORIGINAL),
    }
}

fn source_changed() -> CheckResult {
    let archive_hash = BlobId::of(CHANGED);
    CheckResult::SourceChanged {
        version: SourceVersionId::derive(&source(), &archive_hash),
        archive_hash,
        extraction: extraction(CHANGED),
    }
}

/// `results` checked in the same second on one device, recorded in the given order, each in its
/// own transaction.
fn recorded_in_order(results: Vec<CheckResult>) -> Vec<StoredCheck> {
    results
        .into_iter()
        .zip(1..)
        .map(|(result, order)| StoredCheck {
            check: RecordedCheck {
                checked_at: now(),
                checked_on_device: "alpha".into(),
                result,
            },
            recorded: RecordingOrder::new(order, 1),
        })
        .collect()
}

/// The state of the checks, which must not depend on the order they are listed in.
fn state(checks: &[StoredCheck]) -> RecheckState {
    let state = recheck_state(&quote(), checks);
    let mut reversed = checks.to_vec();
    reversed.reverse();
    assert_eq!(recheck_state(&quote(), &reversed), state);
    state
}

#[test]
fn a_verification_recorded_after_a_source_change_in_the_same_second_counts() {
    let checks = recorded_in_order(vec![source_changed(), verified()]);
    let state = state(&checks);
    assert!(state.is_verified(), "{state:?}");
    assert_eq!(state.last_success().by, VerifiedBy::Refetch);
}

#[test]
fn a_source_change_recorded_after_a_verification_in_the_same_second_counts() {
    let checks = recorded_in_order(vec![verified(), source_changed()]);
    let RecheckState::ToBeRechecked { reason, at, .. } = state(&checks) else {
        panic!("the source change was recorded last");
    };
    assert_eq!(
        reason,
        RecheckReason::SourceChanged {
            archive_hash: BlobId::of(CHANGED),
        }
    );
    assert_eq!(at, now());
}

#[test]
fn an_unreachable_source_recorded_after_a_source_change_in_the_same_second_counts() {
    let checks = recorded_in_order(vec![source_changed(), CheckResult::Unreachable]);
    assert!(
        matches!(state(&checks), RecheckState::Unreachable { .. }),
        "the failed fetch was recorded last"
    );
}

#[test]
fn the_last_success_is_the_success_recorded_last_in_the_same_second() {
    for (results, by) in [
        (vec![verified(), full_copy()], VerifiedBy::FullCopy),
        (vec![full_copy(), verified()], VerifiedBy::Refetch),
    ] {
        let checks = recorded_in_order(results);
        assert_eq!(state(&checks).last_success().by, by);
    }
}

#[test]
fn a_check_in_the_second_of_the_intake_comes_after_the_intake() {
    // The intake device sorts after the check's device; the check still comes later.
    let checks = recorded_in_order(vec![verified()]);
    let last = state(&checks).last_success().clone();
    assert_eq!(
        (last.by, last.device.as_str()),
        (VerifiedBy::Refetch, "alpha")
    );
}
