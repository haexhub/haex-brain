//! The re-check of a quote by fetching its source again, as a pure decision (FR-097, FR-098,
//! SC-040). The caller fetches, extracts and looks for the quote in the text in memory; this
//! module says what that observation means, which check to record and which state to show.
//! Excerpts are never touched: whatever the outcome, a quote keeps its evidence excerpt.

use crate::ids::{ArchiveHash, BlobId, SourceExtractionId, SourceId, SourceVersionId};
use crate::ports::Timestamp;

#[cfg(test)]
#[path = "recheck_tests.rs"]
mod recheck_tests;

#[cfg(test)]
#[path = "recheck_order_tests.rs"]
mod recheck_order_tests;

/// A quote as stored: the source version and extraction it was verified in at intake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteRecord {
    pub source: SourceId,
    /// The source version's fingerprint hash (original bytes, or a repository's commit record).
    pub archive_hash: ArchiveHash,
    pub extraction: SourceExtractionId,
    pub verified_at: Timestamp,
    pub verified_on_device: String,
}

impl QuoteRecord {
    pub fn version(&self) -> SourceVersionId {
        SourceVersionId::derive(&self.source, &self.archive_hash)
    }
}

/// The outcome names a quote check is stored under (data-model `QuoteCheck.outcome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CheckOutcome {
    Verified,
    VerifiedAgainstFullCopy,
    QuoteMissing,
    SourceChanged,
    Unreachable,
}

impl CheckOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            CheckOutcome::Verified => "verified",
            CheckOutcome::VerifiedAgainstFullCopy => "verified_against_full_copy",
            CheckOutcome::QuoteMissing => "quote_missing",
            CheckOutcome::SourceChanged => "source_changed",
            CheckOutcome::Unreachable => "unreachable",
        }
    }
}

/// What a recorded check found. A verification or a missing quote names the extraction it
/// looked in, always one of the quote's own source version; a changed source names its new
/// version, archive hash and extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckResult {
    Verified {
        extraction: SourceExtractionId,
    },
    VerifiedAgainstFullCopy {
        extraction: SourceExtractionId,
    },
    QuoteMissing {
        extraction: SourceExtractionId,
    },
    SourceChanged {
        version: SourceVersionId,
        archive_hash: ArchiveHash,
        extraction: SourceExtractionId,
    },
    Unreachable,
}

impl CheckResult {
    pub fn outcome(&self) -> CheckOutcome {
        match self {
            CheckResult::Verified { .. } => CheckOutcome::Verified,
            CheckResult::VerifiedAgainstFullCopy { .. } => CheckOutcome::VerifiedAgainstFullCopy,
            CheckResult::QuoteMissing { .. } => CheckOutcome::QuoteMissing,
            CheckResult::SourceChanged { .. } => CheckOutcome::SourceChanged,
            CheckResult::Unreachable => CheckOutcome::Unreachable,
        }
    }

    /// A key that orders results of one second and one recording, as checks written in one
    /// transaction are: a failure after a verification, so that such a tie is never shown as
    /// verified; the rest only makes the order total.
    fn tie_key(&self) -> (u8, String) {
        match self {
            CheckResult::Verified { extraction } => (0, extraction.to_string()),
            CheckResult::VerifiedAgainstFullCopy { extraction } => (1, extraction.to_string()),
            CheckResult::Unreachable => (2, String::new()),
            CheckResult::QuoteMissing { extraction } => (3, extraction.to_string()),
            CheckResult::SourceChanged {
                version,
                archive_hash,
                extraction,
            } => (4, format!("{version}:{archive_hash}:{extraction}")),
        }
    }
}

/// One appended quote check (data-model `QuoteCheck`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCheck {
    pub checked_at: Timestamp,
    pub checked_on_device: String,
    pub result: CheckResult,
}

/// Where a stored check falls in the order of recording, the same on every device: the hybrid
/// logical clock its row was stamped with, its time and then its node. Checks written in one
/// transaction share it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordingOrder {
    time: u64,
    node: u128,
}

impl RecordingOrder {
    pub fn new(time: u64, node: u128) -> Self {
        Self { time, node }
    }
}

/// A check as read back from the store, with its place in the order of recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCheck {
    pub check: RecordedCheck,
    pub recorded: RecordingOrder,
}

/// The key the latest check is chosen by: the time to the second, then the order of recording,
/// which tells apart checks made within one second. The intake has no recording and comes
/// before every check, since a check needs the stored quote.
type LatestKey<'a> = (Timestamp, Option<RecordingOrder>, (u8, String), &'a str);

fn latest_key(stored: &StoredCheck) -> LatestKey<'_> {
    (
        stored.check.checked_at,
        Some(stored.recorded),
        stored.check.result.tie_key(),
        stored.check.checked_on_device.as_str(),
    )
}

/// A full copy whose bytes were read on this device. It can only be made from the bytes, so a
/// full-copy row without readable bytes can never stand in for one (FR-098).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFullCopy {
    original_hash: ArchiveHash,
    extraction: SourceExtractionId,
    quote_found: bool,
}

impl LocalFullCopy {
    /// `extraction` and `quote_found` describe the text extracted from these bytes.
    pub fn read(bytes: &[u8], extraction: SourceExtractionId, quote_found: bool) -> Self {
        Self {
            original_hash: BlobId::of(bytes),
            extraction,
            quote_found,
        }
    }
}

/// What a re-check observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation {
    /// The source was fetched again. `extraction` is the extraction of the fetched text and
    /// `quote_found` whether the quote occurs in it; both matter only when the version is the
    /// same.
    Fetched {
        archive_hash: ArchiveHash,
        extraction: SourceExtractionId,
        quote_found: bool,
    },
    /// The source could not be fetched; `full_copy` is a full copy read on this device, if any.
    Unreachable { full_copy: Option<LocalFullCopy> },
}

/// How a successful verification was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VerifiedBy {
    Intake,
    FullCopy,
    Refetch,
}

/// The latest successful verification of a quote: when, where and against which version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastVerification {
    pub at: Timestamp,
    pub device: String,
    pub version: SourceVersionId,
    pub archive_hash: ArchiveHash,
    pub by: VerifiedBy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecheckDecision {
    /// Same version, quote found. `new_extraction` asks the caller to record the extraction's
    /// fingerprint, because another extractor or normalizer produced it.
    Verified {
        extraction: SourceExtractionId,
        new_extraction: bool,
    },
    /// The source was unreachable and a readable full copy with the equal hash holds the quote.
    VerifiedAgainstFullCopy {
        extraction: SourceExtractionId,
        new_extraction: bool,
    },
    /// Same version (fetched, or as a matching full copy), quote not found: claims citing the
    /// quote are to be rechecked.
    QuoteMissing {
        extraction: SourceExtractionId,
        new_extraction: bool,
        against_full_copy: bool,
    },
    /// Different bytes: a new source version and extraction; claims on the old one are to be
    /// rechecked and keep their excerpts.
    SourceChanged {
        version: SourceVersionId,
        archive_hash: ArchiveHash,
        extraction: SourceExtractionId,
    },
    /// Not fetched and no matching full copy at hand: not re-verifiable for now; shown with the
    /// last success.
    Unreachable { last_success: LastVerification },
}

impl RecheckDecision {
    pub fn outcome(&self) -> CheckOutcome {
        match self {
            RecheckDecision::Verified { .. } => CheckOutcome::Verified,
            RecheckDecision::VerifiedAgainstFullCopy { .. } => {
                CheckOutcome::VerifiedAgainstFullCopy
            }
            RecheckDecision::QuoteMissing { .. } => CheckOutcome::QuoteMissing,
            RecheckDecision::SourceChanged { .. } => CheckOutcome::SourceChanged,
            RecheckDecision::Unreachable { .. } => CheckOutcome::Unreachable,
        }
    }

    /// Whether claims citing the quote get `recheck = true`.
    pub fn marks_claims_for_recheck(&self) -> bool {
        matches!(
            self,
            RecheckDecision::QuoteMissing { .. } | RecheckDecision::SourceChanged { .. }
        )
    }

    /// The check to append for this decision.
    pub fn check(&self, checked_at: Timestamp, checked_on_device: &str) -> RecordedCheck {
        let result = match self {
            RecheckDecision::Verified { extraction, .. } => CheckResult::Verified {
                extraction: *extraction,
            },
            RecheckDecision::VerifiedAgainstFullCopy { extraction, .. } => {
                CheckResult::VerifiedAgainstFullCopy {
                    extraction: *extraction,
                }
            }
            RecheckDecision::QuoteMissing { extraction, .. } => CheckResult::QuoteMissing {
                extraction: *extraction,
            },
            RecheckDecision::SourceChanged {
                version,
                archive_hash,
                extraction,
            } => CheckResult::SourceChanged {
                version: *version,
                archive_hash: archive_hash.clone(),
                extraction: *extraction,
            },
            RecheckDecision::Unreachable { .. } => CheckResult::Unreachable,
        };
        RecordedCheck {
            checked_at,
            checked_on_device: checked_on_device.to_owned(),
            result,
        }
    }
}

/// Decides what a re-check observation means for a quote with these earlier checks.
pub fn decide(
    quote: &QuoteRecord,
    checks: &[StoredCheck],
    observation: &Observation,
) -> RecheckDecision {
    match observation {
        Observation::Fetched {
            archive_hash,
            extraction,
            ..
        } if *archive_hash != quote.archive_hash => RecheckDecision::SourceChanged {
            version: SourceVersionId::derive(&quote.source, archive_hash),
            archive_hash: archive_hash.clone(),
            extraction: *extraction,
        },
        Observation::Fetched {
            extraction,
            quote_found,
            ..
        } => same_version(quote, *extraction, *quote_found, false),
        Observation::Unreachable {
            full_copy: Some(copy),
        } if copy.original_hash == quote.archive_hash => {
            same_version(quote, copy.extraction, copy.quote_found, true)
        }
        Observation::Unreachable { .. } => RecheckDecision::Unreachable {
            last_success: last_success(quote, checks),
        },
    }
}

fn same_version(
    quote: &QuoteRecord,
    extraction: SourceExtractionId,
    quote_found: bool,
    against_full_copy: bool,
) -> RecheckDecision {
    let new_extraction = extraction != quote.extraction;
    match (quote_found, against_full_copy) {
        (true, false) => RecheckDecision::Verified {
            extraction,
            new_extraction,
        },
        (true, true) => RecheckDecision::VerifiedAgainstFullCopy {
            extraction,
            new_extraction,
        },
        (false, _) => RecheckDecision::QuoteMissing {
            extraction,
            new_extraction,
            against_full_copy,
        },
    }
}

/// Why a quote is shown as to be rechecked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecheckReason {
    QuoteMissing,
    SourceChanged { archive_hash: ArchiveHash },
}

/// The re-check state shown for a quote (FR-011, FR-098).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecheckState {
    /// The latest check (or the intake) verified the quote.
    Verified(LastVerification),
    /// The latest check found the quote missing or the source changed.
    ToBeRechecked {
        reason: RecheckReason,
        at: Timestamp,
        last_success: LastVerification,
    },
    /// The latest check could not fetch the source: "verified on <date> against version
    /// <hash>, original no longer reachable", with the date of the failed attempt.
    Unreachable {
        last_success: LastVerification,
        attempted_at: Timestamp,
    },
}

impl RecheckState {
    /// Only a verified state may be presented as verified; an unreachable source is never.
    pub fn is_verified(&self) -> bool {
        matches!(self, RecheckState::Verified(_))
    }

    pub fn last_success(&self) -> &LastVerification {
        match self {
            RecheckState::Verified(last)
            | RecheckState::ToBeRechecked {
                last_success: last, ..
            }
            | RecheckState::Unreachable {
                last_success: last, ..
            } => last,
        }
    }
}

/// The state shown for a quote: decided by its latest check, by time and then by the order of
/// recording, with its latest success. The order of `checks` does not matter.
pub fn recheck_state(quote: &QuoteRecord, checks: &[StoredCheck]) -> RecheckState {
    let last_success = last_success(quote, checks);
    let latest = checks
        .iter()
        .max_by(|a, b| latest_key(a).cmp(&latest_key(b)))
        .map(|stored| &stored.check);
    let Some(latest) = latest else {
        return RecheckState::Verified(last_success);
    };
    match &latest.result {
        CheckResult::Verified { .. } | CheckResult::VerifiedAgainstFullCopy { .. } => {
            RecheckState::Verified(last_success)
        }
        CheckResult::QuoteMissing { .. } => RecheckState::ToBeRechecked {
            reason: RecheckReason::QuoteMissing,
            at: latest.checked_at,
            last_success,
        },
        CheckResult::SourceChanged { archive_hash, .. } => RecheckState::ToBeRechecked {
            reason: RecheckReason::SourceChanged {
                archive_hash: archive_hash.clone(),
            },
            at: latest.checked_at,
            last_success,
        },
        CheckResult::Unreachable => RecheckState::Unreachable {
            last_success,
            attempted_at: latest.checked_at,
        },
    }
}

/// The latest successful verification, by the key of the latest check: the intake or a check
/// that verified the quote, against a re-fetch or a matching full copy. Every success is of the
/// quote's own version.
fn last_success(quote: &QuoteRecord, checks: &[StoredCheck]) -> LastVerification {
    let intake = (
        (
            quote.verified_at,
            None,
            (0, quote.extraction.to_string()),
            quote.verified_on_device.as_str(),
        ),
        VerifiedBy::Intake,
    );
    let successes = checks
        .iter()
        .filter_map(|stored| match stored.check.result {
            CheckResult::Verified { .. } => Some((latest_key(stored), VerifiedBy::Refetch)),
            CheckResult::VerifiedAgainstFullCopy { .. } => {
                Some((latest_key(stored), VerifiedBy::FullCopy))
            }
            _ => None,
        });
    let ((at, _, _, device), by) = successes
        .chain([intake])
        .max()
        .expect("the intake verification is always a success");
    LastVerification {
        at,
        device: device.to_owned(),
        version: quote.version(),
        archive_hash: quote.archive_hash.clone(),
        by,
    }
}
