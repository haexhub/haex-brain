//! `brain sources add --keep-full-copy`, `brain sources keep-full-copy`, `brain sources verify`
//! and `brain sources rate` through the binary (T063j, T063m, contracts/cli.md, FR-009, FR-044,
//! FR-096 to FR-098).

mod common;

use brain_core::ids::BlobId;
use common::*;
use serde_json::Value;

/// The page and the integrated pendulum claim; returns the claim's quote id.
fn quote_id(ws: &Workspace) -> String {
    let page = ws.brain(&[
        "wiki", "add-page", "--expert", "Physik", "--title", "Pendel",
    ]);
    assert_eq!(page.status.code(), Some(0), "{}", text(&page));
    let file = ws.proposal("claim.toml", QUOTE);
    let (code, outcome) = ws.json(&["intake", "propose", &file]);
    assert_eq!(code, 0, "{outcome}");
    outcome["claim"]["quotes"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn source_id(ws: &Workspace) -> String {
    let (code, added) = ws.json(&["sources", "add", "pendel.txt"]);
    assert_eq!(code, 0, "{added}");
    added["source"]["id"].as_str().unwrap().to_owned()
}

fn copy_file(ws: &Workspace, bytes: &str) -> std::path::PathBuf {
    let hash = BlobId::of(bytes.as_bytes());
    ws.path().join("data").join("brain").join(hash.as_str())
}

fn changed_source(ws: &Workspace) -> String {
    let changed = SOURCE.replace("Nachwort.", "Anhang.");
    std::fs::write(ws.path().join("pendel.txt"), &changed).unwrap();
    changed
}

#[test]
fn add_with_keep_full_copy_writes_the_copy_and_reports_it() {
    let ws = Workspace::new("add-copy");
    let (code, added) = ws.json(&["sources", "add", "pendel.txt", "--keep-full-copy"]);
    assert_eq!(code, 0, "{added}");
    assert_eq!(added["source"]["keep_full_copy"], true);
    let copy = &added["full_copy"];
    assert_eq!(copy["made"], true);
    assert_eq!(copy["version"], added["version"]["id"]);
    assert_eq!(
        copy["original_hash"],
        BlobId::of(SOURCE.as_bytes()).as_str()
    );
    assert_eq!(
        std::fs::read_to_string(copy_file(&ws, SOURCE)).unwrap(),
        SOURCE
    );
}

#[test]
fn keep_full_copy_attaches_the_copy_to_the_existing_version() {
    let ws = Workspace::new("keep-copy");
    let source = source_id(&ws);
    assert!(!ws.path().join("data").join("brain").exists());
    let shown = ws.brain(&["sources", "keep-full-copy", &source]);
    assert_eq!(shown.status.code(), Some(0), "{}", text(&shown));
    assert!(text(&shown).contains("full copy "), "{}", text(&shown));
    assert!(copy_file(&ws, SOURCE).is_file());
}

#[test]
fn keep_full_copy_of_a_changed_source_names_the_new_and_the_earlier_version() {
    let ws = Workspace::new("keep-changed");
    let (_, added) = ws.json(&["sources", "add", "pendel.txt"]);
    let source = added["source"]["id"].as_str().unwrap().to_owned();
    let earlier = added["version"]["id"].clone();
    let changed = changed_source(&ws);
    let (code, result) = ws.json(&["sources", "keep-full-copy", &source]);
    assert_eq!(code, 0, "{result}");
    assert_eq!(result["full_copy"]["earlier_version"], earlier);
    assert_ne!(result["full_copy"]["version"], earlier);
    assert!(copy_file(&ws, &changed).is_file());
    let shown = ws.brain(&["sources", "keep-full-copy", &source]);
    assert!(text(&shown).contains("full copy "));
}

#[test]
fn keep_full_copy_of_an_unreachable_source_says_why_no_copy_was_made() {
    let ws = Workspace::new("keep-gone");
    let source = source_id(&ws);
    std::fs::remove_file(ws.path().join("pendel.txt")).unwrap();
    let shown = ws.brain(&["sources", "keep-full-copy", &source]);
    assert_eq!(shown.status.code(), Some(3), "{}", text(&shown));
    assert!(
        text(&shown).contains("no full copy was made"),
        "{}",
        text(&shown)
    );
    let (code, result) = ws.json(&["sources", "keep-full-copy", &source]);
    assert_eq!(code, 3);
    assert_eq!(result["full_copy"]["made"], false);
    assert!(result["full_copy"]["reason"].as_str().is_some());
    assert!(!ws.path().join("data").join("brain").exists());
}

#[test]
fn verify_fetches_again_and_prints_the_recheck_state() {
    let ws = Workspace::new("verify");
    let quote = quote_id(&ws);
    let (code, view) = ws.json(&["sources", "verify", &quote]);
    assert_eq!(code, 0, "{view}");
    assert_eq!(view["verified"], true);
    assert_eq!(view["verified_here"], true);

    next_second();
    changed_source(&ws);
    let shown = ws.brain(&["sources", "verify", &quote]);
    assert_eq!(shown.status.code(), Some(1));
    let shown = text(&shown);
    assert!(
        shown.contains("re-check: to be rechecked since "),
        "{shown}"
    );
    assert!(shown.contains("source changed to version "), "{shown}");
    assert!(shown.contains(PARAGRAPH), "the excerpt stays: {shown}");

    next_second();
    std::fs::remove_file(ws.path().join("pendel.txt")).unwrap();
    let (code, view): (i32, Value) = ws.json(&["sources", "verify", &quote]);
    assert_eq!(code, 1);
    let state = view["recheck"].as_str().unwrap();
    assert!(state.ends_with(", original no longer reachable"), "{state}");
    assert_eq!(view["verified"], false);
    assert_eq!(view["excerpt"]["text"], PARAGRAPH);
}

#[test]
fn verify_of_a_source_the_config_no_longer_permits_is_a_permission_failure() {
    let ws = Workspace::new("verify-permit");
    let quote = quote_id(&ws);
    std::fs::write(
        ws.path().join("brain.toml"),
        "[settings]\npermitted_sources = []\n",
    )
    .unwrap();
    let refused = ws.brain(&["sources", "verify", &quote]);
    assert_eq!(refused.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("pendel.txt"));
}

#[test]
fn verify_of_an_unknown_quote_fails() {
    let ws = Workspace::new("verify-unknown");
    let (code, error) = ws.json(&["sources", "verify", "00000000-0000-4000-8000-000000000001"]);
    assert_eq!(code, 1, "{error}");
}

/// The integrated pendulum claim; returns its id and the id of its source.
fn claim_and_source(ws: &Workspace) -> (String, String) {
    quote_id(ws);
    let (code, answer) = ws.json(&["ask", "Pendel"]);
    assert_eq!(code, 0, "{answer}");
    let claim = &answer["claims"][0];
    (
        claim["id"].as_str().unwrap().to_owned(),
        claim["quotes"][0]["source"]["id"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}

fn shown_rating(ws: &Workspace, claim: &str) -> Value {
    let (code, shown) = ws.json(&["wiki", "show", claim]);
    assert_eq!(code, 0, "{shown}");
    shown["quotes"][0]["source"]["rating"].clone()
}

#[test]
fn rate_records_the_users_rating_shows_it_with_the_claim_and_keeps_the_history() {
    let ws = Workspace::new("rate");
    let (claim, source) = claim_and_source(&ws);
    assert_eq!(shown_rating(&ws, &claim), "unrated");

    let (code, rated) = ws.json(&[
        "sources",
        "rate",
        &source,
        "--level",
        "high",
        "--reason",
        "peer reviewed",
    ]);
    assert_eq!(code, 0, "{rated}");
    assert_eq!(rated["source"], source.as_str());
    assert_eq!(rated["rating"]["level"], "high");
    assert_eq!(rated["rating"]["set_by"], "user");
    assert_eq!(rated["rating"]["reasons"][0], "peer reviewed");
    assert_eq!(rated["history"].as_array().unwrap().len(), 1);
    assert_eq!(shown_rating(&ws, &claim), "high");

    next_second();
    let rated = ws.brain(&[
        "sources",
        "rate",
        &source,
        "--level",
        "low",
        "--reason",
        "retracted",
    ]);
    assert_eq!(rated.status.code(), Some(0), "{}", text(&rated));
    let shown = text(&rated);
    let lines: Vec<&str> = shown.lines().collect();
    assert!(lines[0].contains(" rated low by the user on "), "{shown}");
    assert!(lines[0].ends_with(": retracted"), "{shown}");
    assert_eq!(lines[1], "rating history, oldest first (2):", "{shown}");
    assert!(lines[2].starts_with("  high by the user on "), "{shown}");
    assert!(lines[2].ends_with(": peer reviewed"), "{shown}");
    assert!(lines[3].starts_with("  low by the user on "), "{shown}");
    assert_eq!(shown_rating(&ws, &claim), "low");
}

#[test]
fn rate_exits_with_the_codes_of_the_contract() {
    let ws = Workspace::new("rate-codes");
    let source = source_id(&ws);
    let code = |args: &[&str]| ws.brain(args).status.code();
    let rate = |id: &str, level: &str, reason: &str| {
        code(&["sources", "rate", id, "--level", level, "--reason", reason])
    };
    assert_eq!(rate(&source, "trusted", "x"), Some(2), "unknown level");
    assert_eq!(rate("not-an-id", "high", "x"), Some(2), "malformed id");
    assert_eq!(
        code(&["sources", "rate", &source, "--level", "high"]),
        Some(2)
    );
    assert_eq!(rate(&source, "high", "  "), Some(1), "blank reason");
    let unknown = "00000000-0000-4000-8000-000000000001";
    assert_eq!(rate(unknown, "high", "x"), Some(1), "unknown source");
    let (code, rated) = ws.json(&[
        "sources", "rate", &source, "--level", "medium", "--reason", "x",
    ]);
    assert_eq!(code, 0, "{rated}");
    assert_eq!(
        rated["history"].as_array().unwrap().len(),
        1,
        "only one was written"
    );
}
