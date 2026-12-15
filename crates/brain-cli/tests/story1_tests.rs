//! Quickstart "Story 1", steps 1 to 7, end to end through the `brain` binary against a temporary
//! data directory (T063, T063k).

mod common;

use brain_core::ids::BlobId;
use common::*;
use rusqlite::Connection;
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

/// The tool's database in the workspace, opened read-only.
fn database(ws: &Workspace) -> Connection {
    Connection::open_with_flags(
        ws.path().join("data").join("brain.sqlite"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
}

fn rows(ws: &Workspace, sql: &str, hash: &BlobId) -> i64 {
    database(ws)
        .query_row(sql, [hash.as_str()], |row| row.get(0))
        .unwrap()
}

/// Steps 5 and 6 on one claim: the quote id and the claim id.
fn quoted(ws: &Workspace) -> (String, String) {
    let (claim, outcome) = integrated_claim(ws);
    let quote = outcome["claim"]["quotes"][0]["id"].as_str().unwrap();
    (claim, quote.to_owned())
}

#[test]
fn step_5_a_changed_source_gives_a_second_version_and_marks_the_claim() {
    let ws = Workspace::new("changed");
    let (claim, quote) = quoted(&ws);
    let original = BlobId::of(SOURCE.as_bytes());
    let changed = SOURCE.replace("Nachwort.", "Anhang.");
    std::fs::write(ws.path().join("pendel.txt"), &changed).unwrap();
    let verified = ws.brain(&["sources", "verify", &quote]);
    assert_eq!(verified.status.code(), Some(1), "{}", text(&verified));
    let changed_hash = BlobId::of(changed.as_bytes());
    let shown = text(&verified);
    assert!(
        shown.contains(&format!("source changed to version {changed_hash}")),
        "{shown}"
    );
    let versions: i64 = database(&ws)
        .query_row("SELECT count(*) FROM source_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(versions, 2);
    let (_, view) = ws.json(&["wiki", "show", &claim]);
    assert_eq!(view["recheck"], true);
    assert!(view["warnings"]
        .as_array()
        .unwrap()
        .contains(&Value::from("to be rechecked")));
    let quote = &view["quotes"][0];
    assert_eq!(quote["version"]["original_hash"], original.as_str());
    assert_eq!(quote["version"]["byte_size"], SOURCE.len());
    assert_eq!(quote["excerpt"]["text"], PARAGRAPH);
}

#[test]
fn step_6_a_removed_source_shows_its_last_verification_and_keeps_the_excerpt() {
    let ws = Workspace::new("removed");
    let (claim, quote) = quoted(&ws);
    let original = BlobId::of(SOURCE.as_bytes());
    let (_, intake) = ws.json(&["wiki", "show", &claim]);
    let intake_state = intake["quotes"][0]["recheck"].as_str().unwrap().to_owned();
    std::fs::remove_file(ws.path().join("pendel.txt")).unwrap();
    let verified = ws.brain(&["sources", "verify", &quote]);
    assert_eq!(verified.status.code(), Some(1), "{}", text(&verified));
    let shown = text(&verified);
    let expected = format!("{intake_state}, original no longer reachable");
    assert!(expected.contains(&format!("against version {original}")));
    assert!(
        shown.contains(&expected),
        "missing {expected:?} in\n{shown}"
    );
    assert!(shown.contains(PARAGRAPH), "{shown}");
    assert!(!shown.contains("verified on this device"), "{shown}");
    let (_, view) = ws.json(&["sources", "verify", &quote]);
    assert_eq!(view["verified"], false);
    assert_eq!(view["excerpt"]["text"], PARAGRAPH);
}

#[test]
fn step_7_only_a_source_added_with_keep_full_copy_has_a_copy_and_a_location_report() {
    let ws = Workspace::new("full-copy");
    let kept = "Der Wagen hat die Masse m = 2,00 kg.\n";
    let plain = "Die Kugel hat die Masse m = 0,10 kg.\n";
    std::fs::write(ws.path().join("wagen.txt"), kept).unwrap();
    std::fs::write(ws.path().join("kugel.txt"), plain).unwrap();
    std::fs::write(
        ws.path().join("brain.toml"),
        "[settings]\npermitted_sources = [\"wagen.txt\", \"kugel.txt\"]\n",
    )
    .unwrap();
    let (code, added) = ws.json(&["sources", "add", "kugel.txt"]);
    assert_eq!(code, 0, "{added}");
    assert!(added["full_copy"].is_null());
    assert!(!ws.path().join("data").join("brain").exists());
    let (code, added) = ws.json(&["sources", "add", "wagen.txt", "--keep-full-copy"]);
    assert_eq!(code, 0, "{added}");
    assert_eq!(added["full_copy"]["made"], true);
    let (kept, plain) = (BlobId::of(kept.as_bytes()), BlobId::of(plain.as_bytes()));
    let brain = ws.path().join("data").join("brain");
    assert!(brain.join(kept.as_str()).is_file());
    assert!(!brain.join(plain.as_str()).exists());
    let report = "SELECT count(*) FROM archive_location_report WHERE sha256 = ?1 AND present = 1";
    assert_eq!(rows(&ws, report, &kept), 1);
    assert_eq!(rows(&ws, report, &plain), 0);
    let entries = std::fs::read_dir(&brain).unwrap().count();
    assert_eq!(entries, 1, "only the kept source has a file under brain/");
}
