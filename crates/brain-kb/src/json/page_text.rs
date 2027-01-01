//! The JSON views of the prose of a page (Story 10, contracts/chat-tools.md): a page with its
//! heads, a stored version, the history, a list of pages and an answer with prose hits.
//!
//! Text of a page version is the owner's own text and no evidence: it is returned in a field
//! named `own_text`, apart from the claims, which come as the claim cards of `claim_json`
//! (rule 0 of contracts/knowledge-access.md).

use brain_core::page_text::Property;
use brain_store::wiki_repo::{Author, StoredPageVersion};
use serde_json::{json, Value};

use super::{claim_json, page_json, time};
use crate::page_search::{FoundPage, PageMatch, ProseAnswer};
use crate::page_text::{
    ClaimReference, LinkView, Mark, PageBacklink, PageText, PageVersionView, ReferenceState,
    StatementView,
};

fn author_json(author: &Author) -> Value {
    match author {
        Author::User => json!({ "kind": "user" }),
        Author::Code { rule } => json!({ "kind": "code", "ref": rule }),
        Author::Model { reference } => json!({ "kind": "model", "ref": reference }),
    }
}

/// A stored version, as `brain_page_history` lists it and `brain_page_save` returns it.
/// `own_text` is `null` for a version that was removed permanently (FR-061).
pub fn page_version_json(version: &StoredPageVersion) -> Value {
    json!({
        "id": version.id.to_string(),
        "page_id": version.page_id.to_string(),
        "parents": version.parents.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "author": author_json(&version.author),
        "reason": version.reason,
        "at": time(version.at),
        "size": version.size,
        "own_text": version.text,
    })
}

/// The earlier versions of a page, oldest first, each with its text; `own_text` is `null` for a
/// version that was removed permanently.
pub fn page_history_json(versions: &[StoredPageVersion]) -> Value {
    json!({ "versions": versions.iter().map(page_version_json).collect::<Vec<_>>() })
}

/// The pages `brain_page_find` found, each with how it matched: by the filters alone, by its
/// title, or by its prose, which is marked `own_text` as in [`prose_answer_json`] (FR-105).
pub fn pages_json(pages: &[FoundPage]) -> Value {
    let found = |found: &FoundPage| {
        let kind = match found.matched {
            PageMatch::Filter => "filter",
            PageMatch::Title => "title",
            PageMatch::OwnText => "own_text",
        };
        json!({ "page": page_json(&found.page), "kind": kind })
    };
    json!({ "pages": pages.iter().map(found).collect::<Vec<_>>() })
}

/// An answer or a search with the claim hits first and the pages whose own text matched apart
/// from them (FR-105); the gaps say when only prose matched.
pub fn prose_answer_json(answer: &ProseAnswer) -> Value {
    json!({
        "claims": answer.claims.iter().map(claim_json).collect::<Vec<_>>(),
        "prose": answer
            .prose
            .iter()
            .map(|page| json!({ "page": page_json(page), "kind": "own_text" }))
            .collect::<Vec<_>>(),
        "gaps": answer.gaps,
    })
}

/// An opened page: every head, a conflict flag, and who links to it.
pub fn page_text_json(page: &PageText) -> Value {
    json!({
        "page": page_json(&page.page),
        "conflict": page.conflict,
        "heads": page.heads.iter().map(head_json).collect::<Vec<_>>(),
        "backlinks": page.backlinks.iter().map(backlink_json).collect::<Vec<_>>(),
        "unlinked_mentions": page.unlinked_mentions.iter().map(page_json).collect::<Vec<_>>(),
    })
}

fn head_json(head: &PageVersionView) -> Value {
    let text = head.version.text.as_deref().unwrap_or_default();
    let mut view = page_version_json(&head.version);
    view["statements"] = head
        .statements
        .iter()
        .map(|statement| statement_json(text, statement))
        .collect();
    view["references"] = head.references.iter().map(reference_json).collect();
    view["links"] = head.links.iter().map(link_json).collect();
    view["tags"] = json!(head.tags);
    view["properties"] = head.properties.iter().map(property_json).collect();
    view
}

fn statement_json(text: &str, statement: &StatementView) -> Value {
    let mark = match statement.mark {
        Mark::Verified => "verified",
        Mark::OwnNote => "own_note",
    };
    json!({
        "own_text": text.get(statement.range.clone()),
        "range": [statement.range.start, statement.range.end],
        "mark": mark,
        "claim_ids": statement.claims.iter().map(ToString::to_string).collect::<Vec<_>>(),
    })
}

/// A reference or an embed: the claim as its card, `resting` or `missing`.
fn reference_json(reference: &ClaimReference) -> Value {
    let (state, claim) = match &reference.state {
        ReferenceState::Present(view) => ("present", claim_json(view)),
        ReferenceState::Resting => ("resting", Value::Null),
        ReferenceState::Missing => ("missing", Value::Null),
    };
    json!({
        "claim_id": reference.id.to_string(),
        "embed": reference.embed,
        "state": state,
        "claim": claim,
    })
}

fn link_json(link: &LinkView) -> Value {
    json!({
        "target": link.target,
        "heading": link.heading,
        "alias": link.alias,
        "embed": link.embed,
        "page": link.page.as_ref().map(page_json),
    })
}

fn backlink_json(link: &PageBacklink) -> Value {
    json!({ "page": page_json(&link.page), "structural": link.structural, "prose": link.prose })
}

fn property_json(property: &Property) -> Value {
    json!({ "key": property.key, "value": property.value, "position": property.position })
}

#[cfg(test)]
#[path = "page_text_tests.rs"]
mod tests;
