//! Quickstart "Story 1", steps 1 to 4, end to end through the `brain` binary against a temporary
//! data directory (T063; steps 5 to 7 follow with T063k).

mod common;

use brain_core::ids::BlobId;
use common::*;
use serde_json::Value;

/// Steps 1 and 2: the page, then the proposal; returns the claim id.
fn integrated_claim(ws: &Workspace) -> (String, Value) {
    let page = ws.brain(&[
        "wiki", "add-page", "--expert", "Physik", "--title", "Pendel",
    ]);
    assert_eq!(page.status.code(), Some(0), "{}", text(&page));
    let file = ws.proposal("claim.toml", QUOTE);
    let (code, outcome) = ws.json(&["intake", "propose", &file]);
    assert_eq!(code, 0, "{outcome}");
    let claim = outcome["claim"]["id"].as_str().unwrap().to_owned();
    (claim, outcome)
}

#[test]
fn step_1_2_a_quoted_claim_is_integrated_with_its_excerpt_unrated_and_without_files() {
    let ws = Workspace::new("integrate");
    let (_, outcome) = integrated_claim(&ws);
    assert_eq!(outcome["stage"], "integrated");
    assert_eq!(outcome["checks"]["quote"], "passed");
    let claim = &outcome["claim"];
    assert_eq!(claim["credibility"]["level"], "unrated");
    let quote = &claim["quotes"][0];
    assert_eq!(quote["text"], QUOTE);
    assert_eq!(quote["verified"], true);
    assert_eq!(quote["source"]["rating"], "unrated");
    let excerpt = quote["excerpt"]["text"].as_str().unwrap();
    assert_eq!(excerpt, PARAGRAPH);
    assert!(excerpt.contains(QUOTE) && excerpt.chars().count() <= 1500);
    assert_eq!(quote["excerpt"]["cut"], "paragraph");
    assert!(!ws.path().join("data").join("brain").exists());
}

#[test]
fn step_3_a_quote_altered_by_one_word_is_rejected_as_not_found() {
    let ws = Workspace::new("reject");
    integrated_claim(&ws);
    let altered = QUOTE.replace("mathematisches", "einfaches");
    let file = ws.proposal("altered.toml", &altered);
    let (code, outcome) = ws.json(&["intake", "propose", &file]);
    assert_eq!(code, 1, "{outcome}");
    assert_eq!(outcome["stage"], "rejected");
    let reason = outcome["rejection"].as_str().unwrap();
    assert!(reason.contains("quote not found"), "{reason}");
    assert!(outcome["claim"].is_null());
}

#[test]
fn step_4_wiki_show_gives_quote_excerpt_offsets_fingerprint_and_retrieval_time() {
    let ws = Workspace::new("show");
    let (claim, _) = integrated_claim(&ws);
    let shown = ws.brain(&["wiki", "show", &claim]);
    assert_eq!(shown.status.code(), Some(0));
    let shown = text(&shown);
    let original = BlobId::of(SOURCE.as_bytes()).to_string();
    for expected in [
        QUOTE,
        PARAGRAPH,
        "excerpt [9..",
        &format!("original hash {original}"),
        &format!("size {} bytes", SOURCE.len()),
        "content type text/plain",
        "text hash ",
        "retrieved 20",
        "re-check: verified on ",
    ] {
        assert!(shown.contains(expected), "missing {expected:?} in\n{shown}");
    }
    let (code, view) = ws.json(&["wiki", "show", &claim]);
    assert_eq!(code, 0);
    let version = &view["quotes"][0]["version"];
    assert_eq!(version["original_hash"], original.as_str());
    assert_eq!(version["byte_size"], SOURCE.len());
    assert!(view["quotes"][0]["excerpt"]["end"].as_u64().unwrap() > 9);
}

#[test]
fn an_empty_data_directory_answers_with_a_gap_and_the_claim_is_found_after_intake() {
    let ws = Workspace::new("empty");
    let (code, answer) = ws.json(&["ask", "Masse Pendel"]);
    assert_eq!(code, 0);
    assert_eq!(answer["claims"].as_array().unwrap().len(), 0);
    assert_eq!(
        answer["gaps"][0],
        "the wiki holds no claim for: Masse Pendel"
    );
    let (claim, _) = integrated_claim(&ws);
    let (_, answer) = ws.json(&["ask", "Masse Pendel"]);
    assert_eq!(answer["claims"][0]["id"], claim.as_str());
    let (_, found) = ws.json(&["wiki", "search", "Masse"]);
    assert_eq!(found["claims"][0]["id"], claim.as_str());
}

#[test]
fn a_missing_config_or_data_directory_is_a_usage_error() {
    let ws = Workspace::new("usage");
    let missing = ws.run(&["--data", "data", "--config", "fehlt.toml", "ask", "x"]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("fehlt.toml"));
    let no_data = ws.run(&["ask", "x"]);
    assert_eq!(no_data.status.code(), Some(2));
    let (code, error) = ws.json(&["wiki", "show", "kein-id"]);
    assert_eq!(code, 2);
    assert_eq!(error["exit_code"], 2);
}

#[test]
fn a_source_the_config_does_not_permit_is_a_permission_failure() {
    let ws = Workspace::new("permit");
    std::fs::write(ws.path().join("fremd.txt"), SOURCE).unwrap();
    let refused = ws.brain(&["sources", "add", "fremd.txt"]);
    assert_eq!(refused.status.code(), Some(3));
    let added = ws.brain(&["sources", "add", "pendel.txt"]);
    assert_eq!(added.status.code(), Some(0), "{}", text(&added));
    assert!(!ws.path().join("data").join("brain").exists());
}

#[test]
fn wiki_show_on_a_page_lists_its_claims() {
    let ws = Workspace::new("page");
    let (claim, outcome) = integrated_claim(&ws);
    let page = outcome["claim"]["page"]["id"].as_str().unwrap().to_owned();
    let (code, view) = ws.json(&["wiki", "show", &page]);
    assert_eq!(code, 0);
    assert_eq!(view["page"]["title"], "Pendel");
    assert_eq!(view["claims"][0]["id"], claim.as_str());
    assert_eq!(view["claims"][0]["status"], "integrated");
}
