use uuid::Uuid;

use super::*;
use crate::ids::{BlobId, ExtractionFingerprint, SourceExtractionId, SourceId, SourceVersionId};
use crate::ports::Timestamp;

const ORIGINAL: &[u8] = b"%PDF original bytes";

fn at(day: i64) -> Timestamp {
    Timestamp::from_unix_seconds(1_765_000_000 + day * 86_400)
}

fn source() -> SourceId {
    SourceId::from_uuid(Uuid::from_u128(7))
}

fn extraction(archive: &[u8], extractor: &str, text: &[u8]) -> SourceExtractionId {
    let version = SourceVersionId::derive(&source(), &BlobId::of(archive));
    let fingerprint =
        ExtractionFingerprint::new(BlobId::of(text), extractor, "quote-normalize/1").unwrap();
    SourceExtractionId::derive(&version, None, &fingerprint)
}

fn stored() -> QuoteRecord {
    QuoteRecord {
        source: source(),
        archive_hash: BlobId::of(ORIGINAL),
        extraction: extraction(ORIGINAL, "pdf/1", b"text"),
        verified_at: at(0),
        verified_on_device: "laptop".into(),
    }
}

fn fetched(archive: &[u8], extraction: SourceExtractionId, quote_found: bool) -> Observation {
    Observation::Fetched {
        archive_hash: BlobId::of(archive),
        extraction,
        quote_found,
    }
}

/// A place in the order of recording; checks given the same one were written in one transaction.
fn recorded(order: u64) -> RecordingOrder {
    RecordingOrder::new(order, 1)
}

/// A check on `day`, recorded in that day's transaction.
fn check(day: i64, result: CheckResult) -> StoredCheck {
    StoredCheck {
        check: RecordedCheck {
            checked_at: at(day),
            checked_on_device: "phone".into(),
            result,
        },
        recorded: recorded(day as u64),
    }
}

fn intake_success() -> LastVerification {
    let quote = stored();
    LastVerification {
        at: at(0),
        device: "laptop".into(),
        version: quote.version(),
        archive_hash: quote.archive_hash,
        by: VerifiedBy::Intake,
    }
}

/// Decides, appends the resulting check and returns the decision with the state shown after it.
fn run(checks: &[StoredCheck], observation: &Observation) -> (RecheckDecision, RecheckState) {
    let quote = stored();
    let decision = decide(&quote, checks, observation);
    let mut all = checks.to_vec();
    all.push(StoredCheck {
        check: decision.check(at(30), "phone"),
        recorded: recorded(30),
    });
    (decision, recheck_state(&quote, &all))
}

#[test]
fn an_unchanged_source_is_verified_again_as_the_same_version() {
    let quote = stored();
    let (decision, state) = run(&[], &fetched(ORIGINAL, quote.extraction, true));
    assert_eq!(
        decision,
        RecheckDecision::Verified {
            extraction: quote.extraction,
            new_extraction: false,
        }
    );
    assert_eq!(decision.outcome(), CheckOutcome::Verified);
    assert!(!decision.marks_claims_for_recheck());
    let RecheckState::Verified(last) = state else {
        panic!("{state:?}");
    };
    assert_eq!((last.at, last.by), (at(30), VerifiedBy::Refetch));
    assert_eq!(last.version, quote.version());
}

#[test]
fn the_same_version_without_the_quote_marks_the_claim_to_be_rechecked() {
    let quote = stored();
    let (decision, state) = run(&[], &fetched(ORIGINAL, quote.extraction, false));
    assert_eq!(
        decision,
        RecheckDecision::QuoteMissing {
            extraction: quote.extraction,
            new_extraction: false,
            against_full_copy: false,
        }
    );
    assert!(decision.marks_claims_for_recheck());
    assert_eq!(
        state,
        RecheckState::ToBeRechecked {
            reason: RecheckReason::QuoteMissing,
            at: at(30),
            last_success: intake_success(),
        }
    );
    assert!(!state.is_verified());
}

#[test]
fn changed_bytes_are_a_new_version_whatever_the_quote_and_the_excerpt_stays() {
    let quote = stored();
    let changed = b"%PDF corrected bytes";
    let other = extraction(changed, "pdf/1", b"text");
    let expected = RecheckDecision::SourceChanged {
        version: SourceVersionId::derive(&quote.source, &BlobId::of(changed)),
        archive_hash: BlobId::of(changed),
        extraction: other,
    };
    for found in [true, false] {
        let (decision, state) = run(&[], &fetched(changed, other, found));
        assert_eq!(decision, expected);
        assert_eq!(
            decision.check(at(30), "phone").result,
            CheckResult::SourceChanged {
                version: SourceVersionId::derive(&quote.source, &BlobId::of(changed)),
                archive_hash: BlobId::of(changed),
                extraction: other,
            }
        );
        assert_eq!(decision.outcome(), CheckOutcome::SourceChanged);
        assert!(decision.marks_claims_for_recheck());
        assert_eq!(
            state,
            RecheckState::ToBeRechecked {
                reason: RecheckReason::SourceChanged {
                    archive_hash: BlobId::of(changed),
                },
                at: at(30),
                last_success: intake_success(),
            }
        );
    }
}

#[test]
fn tied_successes_use_the_same_order_for_the_state_and_last_success() {
    let quote = stored();
    // One second and one recording: only the kind and the device are left to order them.
    let tied = |device: &str, result| StoredCheck {
        check: RecordedCheck {
            checked_at: at(5),
            checked_on_device: device.into(),
            result,
        },
        recorded: recorded(5),
    };
    let checks = [
        tied(
            "A",
            CheckResult::Verified {
                extraction: quote.extraction,
            },
        ),
        tied(
            "B",
            CheckResult::VerifiedAgainstFullCopy {
                extraction: quote.extraction,
            },
        ),
    ];

    let RecheckState::Verified(last) = recheck_state(&quote, &checks) else {
        panic!("both checks succeeded");
    };
    assert_eq!((last.by, last.device.as_str()), (VerifiedBy::FullCopy, "B"));
}

#[test]
fn an_unreachable_source_shows_its_last_success_and_is_not_verified() {
    let (decision, state) = run(&[], &Observation::Unreachable { full_copy: None });
    assert_eq!(
        decision,
        RecheckDecision::Unreachable {
            last_success: intake_success(),
        }
    );
    assert_eq!(decision.outcome(), CheckOutcome::Unreachable);
    assert!(!decision.marks_claims_for_recheck());
    assert_eq!(
        state,
        RecheckState::Unreachable {
            last_success: intake_success(),
            attempted_at: at(30),
        }
    );
    assert!(!state.is_verified());
    assert_eq!(state.last_success(), &intake_success());
}

#[test]
fn the_last_success_of_an_unreachable_source_may_come_from_a_later_re_fetch() {
    let quote = stored();
    let checks = [
        check(
            5,
            CheckResult::Verified {
                extraction: quote.extraction,
            },
        ),
        check(9, CheckResult::Unreachable),
    ];
    let (_, state) = run(&checks, &Observation::Unreachable { full_copy: None });
    let RecheckState::Unreachable {
        last_success,
        attempted_at,
    } = state
    else {
        panic!("{state:?}");
    };
    assert_eq!(attempted_at, at(30));
    assert_eq!(
        (last_success.at, last_success.by),
        (at(5), VerifiedBy::Refetch)
    );
    assert_eq!(last_success.device, "phone");
    assert_eq!(last_success.archive_hash, quote.archive_hash);
}

#[test]
fn a_readable_full_copy_with_the_equal_hash_verifies_an_unreachable_source() {
    let quote = stored();
    let copy = LocalFullCopy::read(ORIGINAL, quote.extraction, true);
    let (decision, state) = run(
        &[],
        &Observation::Unreachable {
            full_copy: Some(copy),
        },
    );
    assert_eq!(
        decision,
        RecheckDecision::VerifiedAgainstFullCopy {
            extraction: quote.extraction,
            new_extraction: false,
        }
    );
    assert_eq!(decision.outcome(), CheckOutcome::VerifiedAgainstFullCopy);
    let RecheckState::Verified(last) = &state else {
        panic!("{state:?}");
    };
    assert_eq!((last.at, last.by), (at(30), VerifiedBy::FullCopy));
    assert!(state.is_verified());
}

#[test]
fn a_full_copy_of_other_bytes_leaves_the_source_unreachable() {
    let quote = stored();
    let copy = LocalFullCopy::read(b"other bytes", quote.extraction, true);
    let (decision, _) = run(
        &[],
        &Observation::Unreachable {
            full_copy: Some(copy),
        },
    );
    assert_eq!(
        decision,
        RecheckDecision::Unreachable {
            last_success: intake_success(),
        }
    );
}

#[test]
fn a_matching_full_copy_without_the_quote_marks_the_claim() {
    let quote = stored();
    let copy = LocalFullCopy::read(ORIGINAL, quote.extraction, false);
    let (decision, _) = run(
        &[],
        &Observation::Unreachable {
            full_copy: Some(copy),
        },
    );
    assert_eq!(
        decision,
        RecheckDecision::QuoteMissing {
            extraction: quote.extraction,
            new_extraction: false,
            against_full_copy: true,
        }
    );
    assert!(decision.marks_claims_for_recheck());
}

#[test]
fn an_extractor_change_under_equal_bytes_is_a_new_extraction_of_the_same_version() {
    // The original hash is equal, but another extractor gives another text hash.
    let quote = stored();
    let reextracted = extraction(ORIGINAL, "pdf/2", b"text, extracted anew");
    assert_ne!(reextracted, quote.extraction);
    let (decision, state) = run(&[], &fetched(ORIGINAL, reextracted, true));
    assert_eq!(
        decision,
        RecheckDecision::Verified {
            extraction: reextracted,
            new_extraction: true,
        }
    );
    assert_eq!(
        decision.check(at(30), "phone").result,
        CheckResult::Verified {
            extraction: reextracted,
        }
    );
    assert!(state.is_verified());
    assert_eq!(state.last_success().version, quote.version());

    let (decision, _) = run(&[], &fetched(ORIGINAL, reextracted, false));
    assert_eq!(
        decision,
        RecheckDecision::QuoteMissing {
            extraction: reextracted,
            new_extraction: true,
            against_full_copy: false,
        }
    );
}

#[test]
fn a_later_successful_re_fetch_replaces_the_unreachable_state() {
    let quote = stored();
    let checks = [check(3, CheckResult::Unreachable)];
    let (_, state) = run(&checks, &fetched(ORIGINAL, quote.extraction, true));
    assert!(matches!(state, RecheckState::Verified(_)));
}

#[test]
fn the_shown_state_does_not_depend_on_the_order_of_the_checks() {
    let quote = stored();
    let checks = vec![
        check(
            2,
            CheckResult::Verified {
                extraction: quote.extraction,
            },
        ),
        check(
            4,
            CheckResult::VerifiedAgainstFullCopy {
                extraction: quote.extraction,
            },
        ),
        check(6, CheckResult::Unreachable),
        // Same second and same recording as the unreachable one, as in one transaction: the
        // failure is shown, not a verification.
        check(
            6,
            CheckResult::Verified {
                extraction: quote.extraction,
            },
        ),
    ];
    let expected = recheck_state(&quote, &checks);
    let mut reversed = checks.clone();
    reversed.reverse();
    let mut rotated = checks.clone();
    rotated.rotate_left(1);
    for order in [reversed, rotated] {
        assert_eq!(recheck_state(&quote, &order), expected);
    }
    let RecheckState::Unreachable { last_success, .. } = expected else {
        panic!("{expected:?}");
    };
    assert_eq!(
        (last_success.at, last_success.by),
        (at(6), VerifiedBy::Refetch)
    );
}

#[test]
fn without_checks_the_intake_verification_is_shown() {
    assert_eq!(
        recheck_state(&stored(), &[]),
        RecheckState::Verified(intake_success())
    );
}

#[test]
fn every_outcome_has_its_stored_name() {
    let names: Vec<&str> = [
        CheckOutcome::Verified,
        CheckOutcome::VerifiedAgainstFullCopy,
        CheckOutcome::QuoteMissing,
        CheckOutcome::SourceChanged,
        CheckOutcome::Unreachable,
    ]
    .into_iter()
    .map(CheckOutcome::as_str)
    .collect();
    assert_eq!(
        names,
        [
            "verified",
            "verified_against_full_copy",
            "quote_missing",
            "source_changed",
            "unreachable"
        ]
    );
}
