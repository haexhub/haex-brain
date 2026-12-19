//! `brain wiki add-page|show|search` and `brain ask`: pages and claims with their provenance,
//! read without a model (FR-011, FR-088).

use brain_core::actor::Actor;
use brain_core::ids::{ClaimId, PageId};
use brain_kb::json::{claim_json, name};
use brain_kb::read::{ask, search, where_from, Query};
use brain_kb::view::ClaimView;
use brain_kb::{pages, KbError};
use brain_store::wiki_repo::PageKind;
use brain_store::StoreError;
use serde_json::json;
use uuid::Uuid;

use crate::error::{CliError, CliResult};
use crate::host::Host;
use crate::output::Report;
use crate::render::claim_text;

pub fn add_page(host: &mut Host, expert: &str, title: &str, kind: PageKind) -> CliResult<Report> {
    let page = pages::add_page(&mut host.conn, &Actor::User, expert, title, kind)?;
    Ok(Report::ok(
        format!(
            "page {} added: {} ({})",
            page.id,
            page.title,
            name(&page.kind)
        ),
        json!({ "id": page.id.to_string(), "title": page.title, "kind": name(&page.kind) }),
    ))
}

pub fn parse_id(text: &str) -> CliResult<Uuid> {
    Uuid::parse_str(text.trim()).map_err(|_| CliError::usage(format!("{text:?} is not an id")))
}

fn is_not_found(error: &KbError) -> bool {
    matches!(error, KbError::Store(StoreError::NotFound { .. }))
}

/// A claim with its provenance, or, for a page id, the page with its claims.
pub fn show(host: &Host, id: &str) -> CliResult<Report> {
    let id = parse_id(id)?;
    let env = host.ports.env();
    match where_from(&host.conn, &env, &Actor::User, ClaimId::from_uuid(id)) {
        Ok(view) => return Ok(Report::ok(claim_text(&view), claim_json(&view))),
        Err(error) if is_not_found(&error) => {}
        Err(error) => return Err(error.into()),
    }
    let page = match pages::page_view(&host.conn, &Actor::User, PageId::from_uuid(id)) {
        Ok(page) => page,
        Err(error) if is_not_found(&error) => {
            return Err(CliError::failed(format!("no claim or page {id}")))
        }
        Err(error) => return Err(error.into()),
    };
    let mut text = vec![format!(
        "page {} ({}): {}",
        page.page.id,
        name(&page.page.kind),
        page.page.title
    )];
    let mut claims = Vec::new();
    for claim in &page.claims {
        text.push(format!(
            "  claim {} [{}, {}]",
            claim.id,
            name(&claim.status),
            name(&claim.ty)
        ));
        claims.push(json!({
            "id": claim.id.to_string(),
            "status": name(&claim.status),
            "type": name(&claim.ty),
        }));
    }
    Ok(Report::ok(
        text.join("\n"),
        json!({
            "page": {
                "id": page.page.id.to_string(),
                "title": page.page.title,
                "kind": name(&page.page.kind),
            },
            "claims": claims,
        }),
    ))
}

fn claims_report(views: &[ClaimView], gaps: &[String]) -> Report {
    let mut text: Vec<String> = views.iter().map(claim_text).collect();
    text.extend(gaps.iter().map(|gap| format!("gap: {gap}")));
    if text.is_empty() {
        text.push("no claim found".into());
    }
    Report::ok(
        text.join("\n\n"),
        json!({ "claims": views.iter().map(claim_json).collect::<Vec<_>>(), "gaps": gaps }),
    )
}

pub fn search_claims(host: &Host, query: &str, expert: Option<&str>) -> CliResult<Report> {
    let query = Query::Terms(query.to_owned());
    let views = search(&host.conn, &host.ports.env(), &Actor::User, &query, expert)?;
    Ok(claims_report(&views, &[]))
}

pub fn ask_wiki(host: &mut Host, question: &str, expert: Option<&str>) -> CliResult<Report> {
    let env = host.ports.env();
    let answer = ask(&mut host.conn, &env, &Actor::User, question, expert)?;
    Ok(claims_report(&answer.claims, &answer.gaps))
}
