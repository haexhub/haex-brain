//! The JSON views of the wiki: a page, a page with its claims, and the claims an `ask` or a
//! `search` returns with the gaps the wiki could not answer.

use brain_store::wiki_repo::StoredPage;
use serde_json::{json, Value};

use super::{claim_json, name};
use crate::pages::PageView;
use crate::view::ClaimView;

#[cfg(test)]
#[path = "wiki_tests.rs"]
mod tests;

pub fn page_json(page: &StoredPage) -> Value {
    json!({
        "id": page.id.to_string(),
        "title": page.title,
        "kind": name(&page.kind),
        "trashed": page.trashed,
    })
}

/// A page with every claim it holds, by id.
pub fn page_view_json(view: &PageView) -> Value {
    let claims: Vec<Value> = view
        .claims
        .iter()
        .map(|claim| {
            json!({
                "id": claim.id.to_string(),
                "status": name(&claim.status),
                "type": name(&claim.ty),
            })
        })
        .collect();
    json!({ "page": page_json(&view.page), "claims": claims })
}

/// The claims of an answer or a search, best first, with what the wiki could not answer.
pub fn claims_json(views: &[ClaimView], gaps: &[String]) -> Value {
    json!({ "claims": views.iter().map(claim_json).collect::<Vec<_>>(), "gaps": gaps })
}
