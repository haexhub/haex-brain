//! The JSON views of the knowledge base: a claim, a quote's origin with its freshness, removal
//! and full-copy location, a fetched source, a rating, a re-check and a full copy; a page, the
//! claims of an answer or search, the prose of a page, disagreements and viewpoints, a proposal's
//! outcome and the list of proposals in the submodules. The vault's chat tools return them (contracts/chat-tools.md). The reading of a
//! proposal given as JSON, the input of `brain_propose`, is here too.

use brain_core::claim::Position;
use brain_core::credibility::{RatedBy, Rating};
use brain_core::freshness::Freshness;
use brain_core::ids::SourceId;
use brain_core::intake::{Content, FrameBasis, FrameLink};
use brain_core::package::license::LicenseStatus;
use brain_core::ports::Timestamp;
use brain_core::recheck::{LastVerification, RecheckReason, RecheckState, VerifiedBy};
use brain_store::archive_report::ArchiveLocation;
use brain_store::history_removal::RemovedMarker;
use brain_store::time::to_text;
use serde::Serialize;
use serde_json::{json, Value};

use crate::full_copy::{FullCopyOutcome, FullCopyResult};
use crate::ratings::SourceRating;
use crate::sources::FetchedSource;
use crate::view::{ClaimView, QuoteOrigin, QuoteView, Warning, Withheld, QUOTED_NOTE};

mod disagreement;
mod page_text;
mod proposal;
mod proposal_input;
mod wiki;

use disagreement::open_disagreement_json;
pub use disagreement::{disagreement_json, disagreements_json, finding_json, viewpoints_json};
pub use page_text::{
    page_history_json, page_text_json, page_version_json, pages_json, prose_answer_json,
};
pub use proposal::{
    checks_json, proposal_json, proposals_json, recorded_json, stored_proposal_json,
};
pub use proposal_input::{proposal_input, structured_value};
pub use wiki::{claims_json, page_json, page_view_json};

#[cfg(test)]
#[path = "json/fixture_tests.rs"]
mod fixture;
#[cfg(test)]
#[path = "json_tests.rs"]
mod tests;

/// The serde name of an enum value, such as `measured_value`.
pub fn name<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    }
}

pub fn time(at: Timestamp) -> String {
    to_text(at)
}

fn content_json(content: Option<&Content>, position: Option<&Position>) -> Value {
    match content {
        Some(Content::Structured(value)) => json!({ "structured": value }),
        Some(Content::FreeText(text)) => json!({ "free_text": text, "position": position }),
        None => Value::Null,
    }
}

fn last(verification: &LastVerification) -> String {
    format!(
        "verified on {} against version {}",
        time(verification.at),
        verification.archive_hash
    )
}

/// The re-check state as a sentence (FR-098).
pub fn recheck_text(state: &RecheckState) -> String {
    match state {
        RecheckState::Verified(verification) => last(verification),
        RecheckState::ToBeRechecked {
            reason,
            at,
            last_success,
        } => {
            let why = match reason {
                RecheckReason::QuoteMissing => "quote not found in the source".to_owned(),
                RecheckReason::SourceChanged { archive_hash } => {
                    format!("source changed to version {archive_hash}")
                }
            };
            format!(
                "to be rechecked since {}: {why}; last {}",
                time(*at),
                last(last_success)
            )
        }
        RecheckState::Unreachable { last_success, .. } => {
            format!("{}, original no longer reachable", last(last_success))
        }
    }
}

/// The last successful verification: when, on which device, against which version and how
/// (FR-093). A match in a full copy is told apart from one in the source fetched again.
fn last_verified_json(verification: &LastVerification) -> Value {
    json!({
        "at": time(verification.at),
        "device": verification.device,
        "version": verification.version.to_string(),
        "original_hash": verification.archive_hash.to_string(),
        "by": match verification.by {
            VerifiedBy::Intake => "intake",
            VerifiedBy::FullCopy => "full_copy",
            VerifiedBy::Refetch => "refetch",
        },
    })
}

/// When the source could not be fetched, if that is what the latest check found (FR-098).
fn failed_attempt_at(state: &RecheckState) -> Option<String> {
    match state {
        RecheckState::Unreachable { attempted_at, .. } => Some(time(*attempted_at)),
        RecheckState::Verified(_) | RecheckState::ToBeRechecked { .. } => None,
    }
}

/// A frame of a claim and whether the source names it or it was worked out (FR-068).
fn frame_json(link: &FrameLink) -> Value {
    json!({
        "frame": link.frame.to_string(),
        "basis": match link.basis {
            FrameBasis::StatedBySource => "stated_by_source",
            FrameBasis::Inferred => "inferred",
        },
    })
}

pub fn warning_text(warning: &Warning) -> String {
    match warning {
        Warning::Expired { since } => format!("expired since {}", time(*since)),
        Warning::ToBeRechecked => "to be rechecked".into(),
    }
}

pub fn freshness_json(freshness: &Freshness) -> Value {
    match freshness {
        Freshness::Fresh { until } => json!({ "state": "fresh", "until": until.map(time) }),
        Freshness::Expired { since } => json!({ "state": "expired", "since": time(*since) }),
    }
}

/// Where a full copy is, as a sentence (FR-093).
pub fn location_text(location: &ArchiveLocation) -> String {
    match location {
        ArchiveLocation::Known { holders } => {
            let holders: Vec<String> = holders
                .iter()
                .map(|h| format!("{} (reported {})", h.device, time(h.checked_at)))
                .collect();
            format!("held by {}", holders.join(", "))
        }
        ArchiveLocation::Unknown { last_checked } => match last_checked {
            Some(at) => format!("location unknown, last confirmed {}", time(*at)),
            None => "location unknown".into(),
        },
    }
}

/// Permanently removed content (FR-061), shown as removed, never as missing.
pub fn removed_json(marker: &RemovedMarker) -> Value {
    json!({ "removed": {
        "id": marker.id,
        "kind": marker.kind,
        "removed_at": time(marker.removed_at),
        "reason": marker.reason,
    }})
}

/// The license of a source as it is stated to a reader: its name when it is known, otherwise
/// `unknown`; an unknown license is never replaced by an assumed one (FR-076).
fn license_json(license: &LicenseStatus) -> Value {
    match license {
        LicenseStatus::Known(known) => json!({ "status": "known", "name": known.name }),
        LicenseStatus::Unknown => json!({ "status": "unknown", "name": null }),
    }
}

pub fn origin_json(origin: &QuoteOrigin) -> Value {
    let (quote, version, extraction) = (&origin.quote, &origin.version, &origin.extraction);
    let withheld = origin.withheld.as_ref();
    json!({
        "id": quote.id.to_string(),
        "text": withheld.is_none().then_some(&quote.text),
        "language": quote.language,
        "note": QUOTED_NOTE,
        "withheld": withheld.map(Withheld::statement),
        "excerpt": {
            "text": withheld.is_none().then_some(&quote.excerpt.text),
            "start": quote.excerpt.span.start(),
            "end": quote.excerpt.span.end(),
            "cut": quote.excerpt.cut.as_str(),
        },
        "page": quote.page,
        "path": quote.location.as_ref().map(|(path, _)| path.as_str().to_owned()),
        "lines": quote.location.as_ref().map(|(_, lines)| [lines.first, lines.last]),
        "source": {
            "id": origin.source.id.to_string(),
            "locator": origin.source.locator,
            "type": name(&origin.source.ty),
            "rating": origin.rating.level.label(),
            "license": license_json(&origin.source.license),
        },
        "primary_chain": origin.primary_chain.iter().map(|source| json!({
            "id": source.id.to_string(),
            "locator": source.locator,
        })).collect::<Vec<_>>(),
        "version": {
            "id": version.id.to_string(),
            "original_hash": version.archive_hash.to_string(),
            "byte_size": version.byte_size,
            "content_type": version.content_type,
            "retrieved_at": time(version.retrieved_at),
            "retrieved_from": version.retrieved_from,
            "revision": version.revision,
            "page_count": version.page_count,
        },
        "extraction": {
            "id": extraction.id.to_string(),
            "text_hash": extraction.fingerprint.text_hash().to_string(),
            "extractor_version": extraction.fingerprint.extractor_version(),
            "normalizer_version": extraction.fingerprint.normalizer_version(),
        },
        "recheck": recheck_text(&origin.recheck),
        "last_verified": last_verified_json(origin.recheck.last_success()),
        "failed_attempt_at": failed_attempt_at(&origin.recheck),
        "verified": origin.recheck.is_verified(),
        "verified_here": origin.verified_here,
        "removed_observations": origin.removed_observations.iter().map(removed_json).collect::<Vec<_>>(),
        "full_copy": origin.full_copy.as_ref().map(|copy| json!({
            "hash": copy.hash.to_string(),
            "held_here": copy.held_here,
            "location": location_text(&copy.location),
        })),
    })
}

pub fn claim_json(view: &ClaimView) -> Value {
    let claim = &view.claim;
    let quotes: Vec<Value> = view
        .quotes
        .iter()
        .map(|quote| match quote {
            QuoteView::Present(origin) => origin_json(origin),
            QuoteView::Removed(marker) => removed_json(marker),
        })
        .collect();
    json!({
        "id": claim.id.to_string(),
        "page": { "id": view.page.id.to_string(), "title": view.page.title },
        "type": name(&claim.ty),
        "class": name(&claim.class),
        "kind": name(&claim.kind),
        "fact_release": name(&claim.fact_release),
        "status": name(&claim.status),
        "evidence_status": claim.evidence_status.as_ref().map(name),
        "valid_from": claim.valid_from.map(time),
        "valid_to": claim.valid_to.map(time),
        "recheck": claim.recheck,
        "resting": claim.resting,
        "content": content_json(view.content.as_ref(), view.position.as_ref()),
        "content_withheld": view.content_withheld.as_ref().map(Withheld::content_statement),
        "frames": view.frames.iter().map(frame_json).collect::<Vec<_>>(),
        "credibility": {
            "level": view.credibility.level.label(),
            "independent_sources": view.credibility.independent_sources,
            "explanation": view.credibility.explain(),
        },
        "freshness": freshness_json(&view.freshness),
        "warnings": view.warnings.iter().map(warning_text).collect::<Vec<_>>(),
        "quotes": quotes,
        "disagreements": view
            .disagreements
            .iter()
            .map(open_disagreement_json)
            .collect::<Vec<_>>(),
    })
}

/// The result of a re-check (FR-097): the quote's origin with its re-check state, or the marker
/// of a removed quote.
pub fn recheck_json(view: &QuoteView) -> Value {
    match view {
        QuoteView::Present(origin) => origin_json(origin),
        QuoteView::Removed(marker) => {
            json!({ "removed": { "id": marker.id, "kind": marker.kind } })
        }
    }
}

pub fn rating_json(rating: &Rating) -> Value {
    let (set_by, rule_id) = match &rating.set_by {
        RatedBy::User => ("user", None),
        RatedBy::Rule(rule) => ("rule", Some(rule.as_str())),
    };
    json!({
        "level": rating.level.label(),
        "set_by": set_by,
        "rule_id": rule_id,
        "reasons": rating.reasons,
        "at": time(rating.at),
    })
}

/// The rating just recorded for `source` with the whole rating history (FR-009).
pub fn source_rating_json(source: SourceId, rated: &SourceRating) -> Value {
    let history: Vec<Value> = rated.history.iter().map(rating_json).collect();
    json!({
        "source": source.to_string(),
        "rating": rating_json(&rated.rating),
        "history": history,
    })
}

/// A fetched source: its fingerprint and retrieval details.
pub fn fetched_json(fetched: &FetchedSource) -> Value {
    let (source, version) = (&fetched.source, &fetched.version);
    let fingerprint = &fetched.extraction.fingerprint;
    json!({
        "source": {
            "id": source.id.to_string(),
            "locator": source.locator,
            "type": name(&source.ty),
            "new": fetched.new_source,
            "keep_full_copy": source.keep_full_copy,
        },
        "version": {
            "id": version.id.to_string(),
            "new": fetched.new_version,
            "original_hash": version.archive_hash.to_string(),
            "byte_size": version.byte_size,
            "content_type": version.content_type,
            "retrieved_at": time(version.retrieved_at),
            "retrieved_from": version.retrieved_from,
        },
        "extraction": {
            "id": fetched.extraction.id.to_string(),
            "text_hash": fingerprint.text_hash().to_string(),
        },
    })
}

/// What a full-copy request did (FR-096).
pub fn full_copy_json(outcome: &FullCopyOutcome) -> Value {
    match outcome {
        FullCopyOutcome::Kept { version, original } => json!({
            "made": true,
            "version": version.to_string(),
            "original_hash": original.to_string(),
        }),
        FullCopyOutcome::KeptForNewVersion {
            version,
            original,
            earlier,
        } => json!({
            "made": true,
            "version": version.to_string(),
            "original_hash": original.to_string(),
            "earlier_version": earlier.to_string(),
        }),
        FullCopyOutcome::NotMade { reason } => json!({ "made": false, "reason": reason }),
    }
}

/// The source of a full-copy request with what the request did (FR-096).
pub fn keep_full_copy_json(result: &FullCopyResult) -> Value {
    let source = &result.source;
    json!({
        "source": {
            "id": source.id.to_string(),
            "locator": source.locator,
            "keep_full_copy": source.keep_full_copy,
        },
        "full_copy": full_copy_json(&result.outcome),
    })
}
