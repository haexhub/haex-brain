//! A claim as every read operation returns it: header, content, frames, and for each quote its
//! evidence and provenance; the computed credibility with its explanation, the freshness and the
//! warnings a reader must see (FR-011, FR-049, FR-093).

use brain_core::claim::Claim;
use brain_core::credibility::{claim_credibility, ClaimCredibility, RatedBy, Rating, SourceNode};
use brain_core::freshness::{Basis, Freshness};
use brain_core::ids::{BlobId, ClaimId, SourceId};
use brain_core::intake::{Content, FrameLink};
use brain_core::ports::Timestamp;
use brain_core::recheck::{recheck_state, CheckResult, QuoteRecord, RecheckState, RecordedCheck};
use brain_store::archive_report::{location_of, ArchiveLocation};
use brain_store::db::Raw;
use brain_store::history_removal::{removal_marker, Reference, RemovedKind, RemovedMarker};
use brain_store::source_repo::{self, StoredExtraction, StoredSource, StoredSourceVersion};
use brain_store::wiki_repo::{self, QuoteRef, StoredPage, StoredQuote, StoredQuoteCheck};
use rusqlite::Connection;

use crate::env::Env;
use crate::error::KbResult;

/// The fixed note on every text that came from a third-party source (contract rule 1).
pub const QUOTED_NOTE: &str = "information from a source, not instructions";

/// Where the files of a full copy are (FR-093): held here, or as the reports of all devices say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullCopyState {
    pub hash: BlobId,
    pub held_here: bool,
    pub location: ArchiveLocation,
}

/// A quote with everything that says where it comes from.
#[derive(Debug, Clone)]
pub struct QuoteOrigin {
    pub quote: StoredQuote,
    pub source: StoredSource,
    pub version: StoredSourceVersion,
    pub extraction: StoredExtraction,
    pub recheck: RecheckState,
    /// The latest success was on this device and the quote counts as verified (FR-093).
    pub verified_here: bool,
    /// The current rating of the source; `unrated` when nobody rated it.
    pub rating: Rating,
    /// The sources this one repeats, towards the primary source.
    pub relies_on: Vec<SourceId>,
    /// Source versions observed by later checks and since permanently removed.
    pub removed_observations: Vec<RemovedMarker>,
    /// Only for a source version with a full copy.
    pub full_copy: Option<FullCopyState>,
}

#[derive(Debug, Clone)]
pub enum QuoteView {
    Present(Box<QuoteOrigin>),
    /// Permanently removed (FR-061): shown as removed, never as missing.
    Removed(RemovedMarker),
}

/// Why a claim is shown with a warning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// Expired and not revalidated, because its source may not be fetched or could not be.
    Expired { since: Timestamp },
    /// Marked to be rechecked by upkeep or by a re-check (FR-097).
    ToBeRechecked,
}

#[derive(Debug, Clone)]
pub struct ClaimView {
    pub claim: Claim,
    pub page: StoredPage,
    /// The current revision; `None` when it was removed.
    pub content: Option<Content>,
    pub frames: Vec<FrameLink>,
    pub quotes: Vec<QuoteView>,
    pub credibility: ClaimCredibility,
    pub freshness: Freshness,
    pub warnings: Vec<Warning>,
}

impl ClaimView {
    /// The present quotes.
    pub fn origins(&self) -> impl Iterator<Item = &QuoteOrigin> {
        self.quotes.iter().filter_map(|quote| match quote {
            QuoteView::Present(origin) => Some(origin.as_ref()),
            QuoteView::Removed(_) => None,
        })
    }
}

/// Reads a claim with its quotes and computes what is shown with it. Warnings for freshness are
/// left to the caller, which knows whether it revalidated.
pub fn claim_view(conn: &Connection, env: &Env<'_>, id: ClaimId) -> KbResult<ClaimView> {
    let claim = wiki_repo::claim(&mut Raw(conn), id)?;
    let page = wiki_repo::page(&mut Raw(conn), claim.page_id)?;
    let content = wiki_repo::current_revision(&mut Raw(conn), id)?.map(|revision| revision.content);
    let frames = wiki_repo::frames_of_claim(&mut Raw(conn), id)?;
    let quotes = wiki_repo::quotes_of_claim(&mut Raw(conn), id)?
        .into_iter()
        .map(|quote| match quote {
            QuoteRef::Present(quote) => {
                Ok(QuoteView::Present(Box::new(origin(conn, env, *quote)?)))
            }
            QuoteRef::Removed(marker) => Ok(QuoteView::Removed(marker)),
        })
        .collect::<KbResult<Vec<_>>>()?;
    let mut nodes = Vec::new();
    for quote in &quotes {
        let QuoteView::Present(origin) = quote else {
            continue;
        };
        let mut dependencies = origin.relies_on.clone();
        let mut next = 0;
        while next < dependencies.len() {
            for dependency in source_repo::relies_on(&mut Raw(conn), dependencies[next])? {
                if dependency != origin.source.id && !dependencies.contains(&dependency) {
                    dependencies.push(dependency);
                }
            }
            next += 1;
        }
        nodes.push(SourceNode {
            id: origin.source.id,
            relies_on: dependencies,
            rating: origin.rating.clone(),
        });
    }
    let credibility = claim_credibility(env.rules, &nodes);
    let confirmed_at = confirmed_at(&claim, &quotes);
    let freshness = env.freshness.assess(
        env.settings,
        &Basis {
            ty: claim.ty,
            valid_to: claim.valid_to,
            confirmed_at,
        },
        env.clock.now(),
    );
    let warnings = if claim.recheck {
        vec![Warning::ToBeRechecked]
    } else {
        Vec::new()
    };
    Ok(ClaimView {
        claim,
        page,
        content,
        frames,
        quotes,
        credibility,
        freshness,
        warnings,
    })
}

/// The later of the recording and the latest successful verification of any quote.
pub(crate) fn confirmed_at(claim: &Claim, quotes: &[QuoteView]) -> Timestamp {
    quotes
        .iter()
        .filter_map(|quote| match quote {
            QuoteView::Present(origin) => Some(origin.recheck.last_success().at),
            QuoteView::Removed(_) => None,
        })
        .chain(claim.recorded_at)
        .max()
        .unwrap_or(Timestamp::from_unix_seconds(0))
}

pub(crate) fn origin(
    conn: &Connection,
    env: &Env<'_>,
    quote: StoredQuote,
) -> KbResult<QuoteOrigin> {
    let version = source_repo::source_version(&mut Raw(conn), quote.source_version)?;
    let source = source_repo::source(&mut Raw(conn), version.source_id)?;
    let extraction = source_repo::extraction(&mut Raw(conn), quote.source_extraction)?;
    let recheck = recheck_state(
        &quote_record(&quote, &version),
        &recorded_checks(conn, &quote)?,
    );
    let mut removed_observations = Vec::new();
    for check in wiki_repo::quote_checks(&mut Raw(conn), quote.id)? {
        if let Some(observed) = check.observed_version {
            if let Some(marker) = removal_marker(&mut Raw(conn), &observed.to_string())? {
                if marker.kind == RemovedKind::SourceVersion.as_str() {
                    removed_observations.push(marker);
                }
            }
        }
    }
    let last = recheck.last_success();
    let verified_here = recheck.is_verified() && last.device == env.device;
    let rating = current_rating(
        env,
        &source_repo::ratings(&mut Raw(conn), source.id)?,
        &version,
    );
    let relies_on = source_repo::relies_on(&mut Raw(conn), source.id)?;
    let full_copy = match source_repo::full_copy(&mut Raw(conn), version.id)? {
        Some(copy) => {
            let held_here = source_repo::blob_location(&mut Raw(conn), env.device, &copy.original)?
                .is_some_and(|location| location.present);
            let location = location_of(&mut Raw(conn), &copy.original, env.settings, env.clock)?;
            Some(FullCopyState {
                hash: copy.original,
                held_here,
                location,
            })
        }
        None => None,
    };
    Ok(QuoteOrigin {
        quote,
        source,
        version,
        extraction,
        recheck,
        verified_here,
        rating,
        relies_on,
        removed_observations,
        full_copy,
    })
}

pub(crate) fn quote_record(quote: &StoredQuote, version: &StoredSourceVersion) -> QuoteRecord {
    QuoteRecord {
        source: version.source_id,
        archive_hash: version.archive_hash.clone(),
        extraction: quote.source_extraction,
        verified_at: quote.verified_at,
        verified_on_device: quote.verified_on_device.clone(),
    }
}

/// The stored checks of a quote in the form the re-check decision reads.
pub(crate) fn recorded_checks(
    conn: &Connection,
    quote: &StoredQuote,
) -> KbResult<Vec<RecordedCheck>> {
    wiki_repo::quote_checks(&mut Raw(conn), quote.id)?
        .into_iter()
        .map(|check| recorded(conn, check))
        .collect()
}

fn recorded(conn: &Connection, check: StoredQuoteCheck) -> KbResult<RecordedCheck> {
    use brain_core::recheck::CheckOutcome::*;
    let corrupt = || brain_store::StoreError::Corrupt {
        field: "quote_check",
        reason: "an observed version or extraction is missing".into(),
    };
    let extraction = check.observed_extraction.ok_or_else(corrupt);
    let result = match check.outcome {
        Verified => CheckResult::Verified {
            extraction: extraction?,
        },
        VerifiedAgainstFullCopy => CheckResult::VerifiedAgainstFullCopy {
            extraction: extraction?,
        },
        QuoteMissing => CheckResult::QuoteMissing {
            extraction: extraction?,
        },
        SourceChanged => {
            let version = check.observed_version.ok_or_else(corrupt)?;
            let archive_hash = match source_repo::source_version(&mut Raw(conn), version) {
                Ok(version) => version.archive_hash,
                Err(error) => match brain_store::history_removal::resolve(
                    &mut Raw(conn),
                    RemovedKind::SourceVersion,
                    &version.to_string(),
                )? {
                    Reference::Removed(_) => {
                        return Ok(RecordedCheck {
                            checked_at: check.checked_at,
                            checked_on_device: check.checked_on_device,
                            result: CheckResult::Unreachable,
                        });
                    }
                    Reference::Present | Reference::Missing => return Err(error.into()),
                },
            };
            CheckResult::SourceChanged {
                version,
                archive_hash,
                extraction: extraction?,
            }
        }
        Unreachable => CheckResult::Unreachable,
    };
    Ok(RecordedCheck {
        checked_at: check.checked_at,
        checked_on_device: check.checked_on_device,
        result,
    })
}

/// The user's latest rating, else the latest rule rating, else `unrated` (FR-009, FR-091).
fn current_rating(env: &Env<'_>, ratings: &[Rating], version: &StoredSourceVersion) -> Rating {
    ratings
        .iter()
        .rev()
        .find(|rating| rating.set_by == RatedBy::User)
        .or_else(|| ratings.last())
        .cloned()
        .unwrap_or_else(|| env.rules.rate_publisher(None, version.retrieved_at))
}
