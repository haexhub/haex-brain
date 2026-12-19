//! A claim as the tool prints it in text: header, content, credibility, freshness, warnings and,
//! for each quote, the evidence excerpt, the source-version fingerprint, the retrieval details
//! and the re-check state (FR-011, FR-093). The JSON views are `brain_kb::json`.

use brain_core::claim::{Atom, Measure, Polarity, StructuredValue, Value as ClaimValue};
use brain_core::freshness::Freshness;
use brain_core::intake::Content;
use brain_kb::json::{location_text, name, recheck_text, time, warning_text};
use brain_kb::view::{ClaimView, QuoteOrigin, QuoteView, QUOTED_NOTE};
use brain_store::history_removal::RemovedMarker;

#[cfg(test)]
#[path = "render_tests.rs"]
mod render_tests;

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

fn freshness_text(freshness: &Freshness) -> String {
    match freshness {
        Freshness::Fresh { until: Some(until) } => format!("fresh until {}", time(*until)),
        Freshness::Fresh { until: None } => "fresh, does not expire".into(),
        Freshness::Expired { since } => format!("expired since {}", time(*since)),
    }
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
