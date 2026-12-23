//! Quote checks (FR-097, FR-098): every later verification of a quote, appended and never
//! changed. A check names what it observed, the version and the extraction it read, and these
//! must be stored, so the reference resolves like any other.

use brain_core::ids::{QuoteId, SourceExtractionId, SourceVersionId};
use brain_core::ports::Timestamp;
use brain_core::recheck::{CheckOutcome, CheckResult, RecordedCheck, RecordingOrder};
use haex_crdt::crdt::columns::HLC_TIMESTAMP_COLUMN;
use haex_crdt::uhlc;
use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use super::quotes::read_quote;
use crate::codec::{timestamp, uuid};
use crate::db::Query;
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::history_removal::removal_marker;
use crate::source_repo::{extraction, source_version};
use crate::time;

#[derive(Debug, Clone)]
pub struct NewQuoteCheck<'a> {
    /// Chosen by the caller, so that the store stays free of randomness.
    pub id: Uuid,
    pub quote: QuoteId,
    pub check: &'a RecordedCheck,
    pub verifier_version: &'a str,
}

/// A check as stored. The archive hash of a changed source lives with its observed version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredQuoteCheck {
    pub id: Uuid,
    pub quote: QuoteId,
    pub checked_at: Timestamp,
    pub checked_on_device: String,
    pub outcome: CheckOutcome,
    pub observed_version: Option<SourceVersionId>,
    pub observed_extraction: Option<SourceExtractionId>,
    pub verifier_version: String,
    /// The place of the row in the order of recording, from the hybrid logical clock haex-crdt
    /// stamped it with; equal on every device, and shared by checks of one transaction.
    pub recorded: RecordingOrder,
}

/// Appends a check of a stored quote. A verification or a missing quote names an extraction of
/// the quote's own version; a changed source names another stored version of the same source,
/// with its archive hash, and an extraction of that version.
pub fn add_quote_check(tx: &mut CrdtTransaction<'_>, new: &NewQuoteCheck<'_>) -> StoreResult<()> {
    let quote_id = new.quote.to_string();
    let Some(quote) = read_quote(tx, &quote_id)? else {
        return Err(match removal_marker(tx, &quote_id)? {
            Some(_) => StoreError::Removed {
                what: "quote",
                id: quote_id,
            },
            None => not_found("quote", quote_id),
        });
    };
    let observed = match &new.check.result {
        CheckResult::Verified { extraction }
        | CheckResult::VerifiedAgainstFullCopy { extraction }
        | CheckResult::QuoteMissing { extraction } => Some((quote.source_version, *extraction)),
        CheckResult::SourceChanged {
            version,
            archive_hash,
            extraction,
        } => {
            let old = source_version(tx, quote.source_version)?;
            let changed = source_version(tx, *version)?;
            if changed.source_id != old.source_id || changed.id == old.id {
                return Err(invalid(
                    "observed version",
                    "a changed source is another version of the quote's own source",
                ));
            }
            if changed.archive_hash != *archive_hash {
                return Err(invalid(
                    "archive hash",
                    "the observed version was fingerprinted from other bytes",
                ));
            }
            Some((*version, *extraction))
        }
        CheckResult::Unreachable => None,
    };
    if let Some((version, observed_extraction)) = observed {
        if extraction(tx, observed_extraction)?.source_version != version {
            return Err(invalid(
                "observed extraction",
                "the extraction belongs to another version than the one observed",
            ));
        }
    }
    tx.execute(
        "INSERT INTO quote_check (id, quote_id, checked_at, checked_on_device, outcome,
                                  observed_source_version_id, observed_source_extraction_id,
                                  verifier_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            new.id.to_string(),
            quote_id,
            time::to_text(new.check.checked_at),
            new.check.checked_on_device,
            new.check.result.outcome().as_str(),
            observed.map(|(version, _)| version.to_string()),
            observed.map(|(_, extraction)| extraction.to_string()),
            new.verifier_version,
        ],
    )?;
    Ok(())
}

/// Every check of a quote, oldest first: by decoded time, then in the order of recording, then
/// by id.
pub fn quote_checks(db: &mut impl Query, quote: QuoteId) -> StoreResult<Vec<StoredQuoteCheck>> {
    let rows = db.query_map(
        &format!(
            "SELECT id, checked_at, checked_on_device, outcome, observed_source_version_id,
                    observed_source_extraction_id, verifier_version, {HLC_TIMESTAMP_COLUMN}
             FROM quote_check WHERE quote_id = ?1 ORDER BY id"
        ),
        &[&quote.to_string()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<String>>(7)?,
            ))
        },
    )?;
    let mut checks = rows
        .into_iter()
        .map(
            |(id, checked_at, device, outcome, version, extraction, verifier, hlc)| {
                Ok(StoredQuoteCheck {
                    id: uuid("quote check id", &id)?,
                    quote,
                    checked_at: timestamp("checked_at", &checked_at)?,
                    checked_on_device: device,
                    outcome: parse_outcome(&outcome)?,
                    observed_version: version
                        .map(|id| uuid("source version id", &id).map(SourceVersionId::from_uuid))
                        .transpose()?,
                    observed_extraction: extraction
                        .map(|id| {
                            uuid("source extraction id", &id).map(SourceExtractionId::from_uuid)
                        })
                        .transpose()?,
                    verifier_version: verifier,
                    recorded: recording_order(hlc.as_deref())?,
                })
            },
        )
        .collect::<StoreResult<Vec<_>>>()?;
    checks.sort_by(|left, right| {
        (left.checked_at, left.recorded, left.id).cmp(&(right.checked_at, right.recorded, right.id))
    });
    Ok(checks)
}

/// The order of recording of a row: its hybrid logical clock, `<time>/<node>` with the time in
/// decimal and the node in hex, compared as numbers.
fn recording_order(hlc: Option<&str>) -> StoreResult<RecordingOrder> {
    let corrupt = |reason: String| StoreError::Corrupt {
        field: "quote_check.haex_hlc_no_sync",
        reason,
    };
    let hlc = hlc.ok_or_else(|| corrupt("the row was never stamped".into()))?;
    let stamp: uhlc::Timestamp = hlc
        .parse()
        .map_err(|error| corrupt(format!("{hlc:?}: {error:?}")))?;
    Ok(RecordingOrder::new(
        stamp.get_time().as_u64(),
        u128::from_le_bytes(stamp.get_id().to_le_bytes()),
    ))
}

fn parse_outcome(text: &str) -> StoreResult<CheckOutcome> {
    use CheckOutcome::*;
    [
        Verified,
        VerifiedAgainstFullCopy,
        QuoteMissing,
        SourceChanged,
        Unreachable,
    ]
    .into_iter()
    .find(|outcome| outcome.as_str() == text)
    .ok_or_else(|| StoreError::Corrupt {
        field: "quote_check.outcome",
        reason: format!("{text:?} is no check outcome"),
    })
}
