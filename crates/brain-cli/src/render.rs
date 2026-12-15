//! A claim as the tool prints it, in text and in JSON: header, content, credibility, freshness,
//! warnings and, for each quote, the evidence excerpt, the source-version fingerprint, the
//! retrieval details and the re-check state (FR-011, FR-093).

use brain_core::claim::{Atom, Measure, Polarity, StructuredValue, Value as ClaimValue};
use brain_core::freshness::Freshness;
use brain_core::intake::Content;
use brain_core::ports::Timestamp;
use brain_core::recheck::{LastVerification, RecheckReason, RecheckState};
use brain_kb::view::{ClaimView, QuoteOrigin, QuoteView, Warning, QUOTED_NOTE};
use brain_store::archive_report::ArchiveLocation;
use brain_store::history_removal::RemovedMarker;
use brain_store::time::to_text;
use serde::Serialize;
use serde_json::{json, Value};

#[cfg(test)]
#[path = "render_tests.rs"]
mod render_tests;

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

fn measure(m: &Measure) -> String {
    let mut text = m.value.to_string();
    if !m.unit.is_empty() {
        text = format!("{text} {}", m.unit);
    }
    match m.uncertainty {
        Some(u) => format!("{text} ± {u}"),
        None => text,
    }
}

fn atom(a: &Atom) -> String {
    match a {
        Atom::Term(text) | Atom::Surface(text) | Atom::Version(text) => text.clone(),
        Atom::Measure(m) => measure(m),
    }
}

fn structured(value: &StructuredValue) -> String {
    let shown = match &value.value {
        ClaimValue::Measure(m) => measure(m),
        ClaimValue::Term(text) | ClaimValue::Text(text) | ClaimValue::Expression(text) => {
            text.clone()
        }
        ClaimValue::Date(date) => match (date.month, date.day) {
            (Some(m), Some(d)) => format!("{:04}-{m:02}-{d:02}", date.year),
            (Some(m), None) => format!("{:04}-{m:02}", date.year),
            _ => format!("{:04}", date.year),
        },
        ClaimValue::Order { relation, other } => format!("{} {}", name(relation), atom(other)),
        ClaimValue::Steps(steps) => steps.join("; "),
    };
    let bounded = value
        .bound_qualifiers
        .iter()
        .map(|bound| match bound {
            brain_core::lang::BoundRelation::LessThan => "<",
            brain_core::lang::BoundRelation::AtMost => "≤",
            brain_core::lang::BoundRelation::GreaterThan => ">",
            brain_core::lang::BoundRelation::AtLeast => "≥",
        })
        .collect::<Vec<_>>();
    let shown = if bounded.is_empty() {
        shown
    } else {
        format!("{} {shown}", bounded.join(" and "))
    };
    let mut text = match &value.property {
        Some(property) => format!("{} / {}: {shown}", atom(&value.subject), atom(property)),
        None => format!("{}: {shown}", atom(&value.subject)),
    };
    if value.polarity == Polarity::Negated {
        text = format!("not {text}");
    }
    if !value.scope.is_empty() {
        let scope: Vec<String> = value.scope.iter().map(atom).collect();
        text = format!("{text} (scope: {})", scope.join(", "));
    }
    if !value.qualifiers.is_empty() {
        let qualifiers: Vec<String> = value.qualifiers.iter().map(atom).collect();
        text = format!("{text} (qualifiers: {})", qualifiers.join(", "));
    }
    if !value.qualification.is_empty() {
        let qualification: Vec<&str> = value
            .qualification
            .iter()
            .map(|kind| match kind {
                brain_core::lang::HedgeKind::Epistemic => "epistemic",
                brain_core::lang::HedgeKind::Reported => "reported",
                brain_core::lang::HedgeKind::Approximation => "approximation",
                brain_core::lang::HedgeKind::Generality => "generality",
                brain_core::lang::HedgeKind::Bound => "bound",
            })
            .collect();
        text = format!("{text} (qualification: {})", qualification.join(", "));
    }
    text
}

fn content_text(content: Option<&Content>) -> String {
    match content {
        Some(Content::Structured(value)) => structured(value),
        Some(Content::FreeText(text)) => text.clone(),
        None => "(revision removed)".into(),
    }
}

fn content_json(content: Option<&Content>) -> Value {
    match content {
        Some(Content::Structured(value)) => json!({ "structured": value }),
        Some(Content::FreeText(text)) => json!({ "free_text": text }),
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

fn warning_text(warning: &Warning) -> String {
    match warning {
        Warning::Expired { since } => format!("expired since {}", time(*since)),
        Warning::ToBeRechecked => "to be rechecked".into(),
    }
}

fn freshness_json(freshness: &Freshness) -> Value {
    match freshness {
        Freshness::Fresh { until } => json!({ "state": "fresh", "until": until.map(time) }),
        Freshness::Expired { since } => json!({ "state": "expired", "since": time(*since) }),
    }
}

fn freshness_text(freshness: &Freshness) -> String {
    match freshness {
        Freshness::Fresh { until: Some(until) } => format!("fresh until {}", time(*until)),
        Freshness::Fresh { until: None } => "fresh, does not expire".into(),
        Freshness::Expired { since } => format!("expired since {}", time(*since)),
    }
}

fn location_text(location: &ArchiveLocation) -> String {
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

fn removed_json(marker: &RemovedMarker) -> Value {
    json!({ "removed": {
        "id": marker.id,
        "kind": marker.kind,
        "removed_at": time(marker.removed_at),
        "reason": marker.reason,
    }})
}

fn removed_text(marker: &RemovedMarker) -> String {
    format!(
        "removed {} {} on {}: {}",
        marker.kind,
        marker.id,
        time(marker.removed_at),
        marker.reason
    )
}

pub fn origin_json(origin: &QuoteOrigin) -> Value {
    let (quote, version, extraction) = (&origin.quote, &origin.version, &origin.extraction);
    json!({
        "id": quote.id.to_string(),
        "text": quote.text,
        "language": quote.language,
        "note": QUOTED_NOTE,
        "excerpt": {
            "text": quote.excerpt.text,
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
        },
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

pub fn origin_text(origin: &QuoteOrigin) -> String {
    let (quote, version, extraction) = (&origin.quote, &origin.version, &origin.extraction);
    let mut lines = vec![
        format!("quote {} ({QUOTED_NOTE})", quote.id),
        format!("  \"{}\"", quote.text),
        format!(
            "  excerpt [{}..{}, {}]: {}",
            quote.excerpt.span.start(),
            quote.excerpt.span.end(),
            quote.excerpt.cut.as_str(),
            quote.excerpt.text
        ),
        format!(
            "  source: {} ({}), rating {}",
            origin.source.locator,
            name(&origin.source.ty),
            origin.rating.level.label()
        ),
        format!(
            "  version {}: original hash {}, size {} bytes, content type {}",
            version.id,
            version.archive_hash,
            version
                .byte_size
                .map_or("unknown".into(), |s| s.to_string()),
            version.content_type.as_deref().unwrap_or("unknown")
        ),
        format!(
            "  retrieved {} from {}",
            time(version.retrieved_at),
            version.retrieved_from
        ),
        format!(
            "  text hash {} ({}, {})",
            extraction.fingerprint.text_hash(),
            extraction.fingerprint.extractor_version(),
            extraction.fingerprint.normalizer_version()
        ),
        format!("  re-check: {}", recheck_text(&origin.recheck)),
    ];
    if origin.verified_here {
        lines.push("  verified on this device".into());
    }
    lines.extend(
        origin
            .removed_observations
            .iter()
            .map(|marker| format!("  observed version: {}", removed_text(marker))),
    );
    if let Some(copy) = &origin.full_copy {
        let place = if copy.held_here {
            "held here".to_owned()
        } else {
            location_text(&copy.location)
        };
        lines.push(format!("  full copy {}: {place}", copy.hash));
    }
    lines.join("\n")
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
        "status": name(&claim.status),
        "recheck": claim.recheck,
        "content": content_json(view.content.as_ref()),
        "frames": view.frames.iter().map(|f| f.frame.to_string()).collect::<Vec<_>>(),
        "credibility": {
            "level": view.credibility.level.label(),
            "independent_sources": view.credibility.independent_sources,
            "explanation": view.credibility.explain(),
        },
        "freshness": freshness_json(&view.freshness),
        "warnings": view.warnings.iter().map(warning_text).collect::<Vec<_>>(),
        "quotes": quotes,
    })
}

pub fn claim_text(view: &ClaimView) -> String {
    let claim = &view.claim;
    let mut lines = vec![
        format!(
            "claim {} [{}, {}, {}]",
            claim.id,
            name(&claim.status),
            name(&claim.ty),
            name(&claim.kind)
        ),
        format!("page: {} ({})", view.page.title, view.page.id),
        format!("content: {}", content_text(view.content.as_ref())),
        format!("credibility: {}", view.credibility.level.label()),
    ];
    lines.extend(
        view.credibility
            .explain()
            .lines()
            .map(|line| format!("  {line}")),
    );
    lines.push(format!("freshness: {}", freshness_text(&view.freshness)));
    for warning in &view.warnings {
        lines.push(format!("warning: {}", warning_text(warning)));
    }
    for quote in &view.quotes {
        lines.push(match quote {
            QuoteView::Present(origin) => origin_text(origin),
            QuoteView::Removed(marker) => removed_text(marker),
        });
    }
    lines.join("\n")
}
