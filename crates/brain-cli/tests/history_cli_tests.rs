//! `brain history remove` (FR-061): a permanent removal runs only after explicit confirmation.

mod common;

use common::*;

/// Integrates the pendulum claim and returns its claim id and source version id.
fn claim_and_version(ws: &Workspace) -> (String, String) {
    ws.brain(&[
        "wiki", "add-page", "--expert", "Physik", "--title", "Pendel",
    ]);
    let file = ws.proposal("claim.toml", QUOTE);
    let (code, outcome) = ws.json(&["intake", "propose", &file]);
    assert_eq!(code, 0, "{outcome}");
    let claim = &outcome["claim"];
    (
        claim["id"].as_str().unwrap().to_owned(),
        claim["quotes"][0]["version"]["id"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}

#[test]
fn a_removal_that_is_not_confirmed_changes_nothing() {
    let ws = Workspace::new("history-declined");
    let (claim, version) = claim_and_version(&ws);
    let declined = ws.brain_with_input(
        &["history", "remove", &version, "--reason", "Test"],
        "nein\n",
    );
    assert_eq!(declined.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&declined.stderr).contains("not confirmed"));
    let (_, view) = ws.json(&["wiki", "show", &claim]);
    assert_eq!(view["quotes"][0]["text"], QUOTE);
}

#[test]
fn a_confirmed_removal_leaves_a_removed_marker_on_the_claim() {
    let ws = Workspace::new("history-confirmed");
    let (claim, version) = claim_and_version(&ws);
    let removed = ws.brain_with_input(
        &["history", "remove", &version, "--reason", "Test"],
        "remove\n",
    );
    assert_eq!(removed.status.code(), Some(0), "{}", text(&removed));
    let (_, view) = ws.json(&["wiki", "show", &claim]);
    assert_eq!(view["quotes"][0]["removed"]["reason"], "Test");
    let again = ws.brain(&["history", "remove", &version, "--reason", "Test", "--yes"]);
    assert_eq!(again.status.code(), Some(1));
}
