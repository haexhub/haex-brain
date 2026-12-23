//! Reading the prose of a page through the facade (Story 10, T153): statements marked verified or
//! as own notes, claim cards, history, and an editor proposal that makes no claim. No `ModelPort`
//! exists in this file (FR-111).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::claim::ClaimStatus;
use brain_core::ids::{ClaimId, PageVersionId};
use brain_core::intake::Stage;
use brain_kb::error::KbError;
use brain_kb::page_text::{
    open_page, open_page_by_title, page_history, save_page_text, Mark, ReferenceState,
};
use brain_kb::propose::propose;
use brain_kb::removal::remove_permanently;
use brain_kb::view::QuoteView;
use brain_store::db::Transactions;
use brain_store::wiki_repo;
use brain_store::StoreError;
use common::page_wiki::{agent, wiki};
use common::*;

#[test]
fn statements_are_verified_with_a_claim_card_or_marked_as_own_notes() {
    let wiki = wiki();
    wiki.save(&wiki.first_text(), None);

    let opened = wiki.open(wiki.page);
    assert!(!opened.conflict);
    let [head] = opened.heads.as_slice() else {
        panic!("one head expected");
    };
    let marks: Vec<Mark> = head.statements.iter().map(|s| s.mark).collect();
    assert_eq!(marks, [Mark::Verified, Mark::Verified, Mark::OwnNote]);
    let text = head.version.text.as_deref().unwrap();
    assert!(text[head.statements[2].range.clone()].starts_with("Das ist meine Vermutung"));
    assert_eq!(head.statements[0].claims, [wiki.pendulum]);

    // A verified statement shows the claim with source, quote and credibility.
    let ReferenceState::Present(card) = &head.references[0].state else {
        panic!("the claim is present");
    };
    assert_eq!(card.claim.id, wiki.pendulum);
    assert_eq!(only_origin(card).quote.text, QUOTE);

    assert_eq!(head.tags, ["mechanik"]);
    let keys: Vec<(&str, &str)> = head
        .properties
        .iter()
        .map(|p| (p.key.as_str(), p.value.as_str()))
        .collect();
    assert_eq!(
        keys,
        [
            ("fach", "Physik"),
            ("themen", "Mechanik"),
            ("themen", "Schwingung")
        ]
    );
    assert_eq!(head.links[0].target, "Schwingung");
    assert_eq!(head.links[0].page.as_ref().unwrap().id, wiki.target);

    // The target lists the backlink, and the tag and the property find the page.
    let target = wiki.open(wiki.target);
    assert_eq!(target.backlinks.len(), 1);
    assert_eq!(target.backlinks[0].page.id, wiki.page);
    assert!(target.backlinks[0].prose);
    let found = wiki
        .test
        .read(|db| wiki_repo::pages_by_tag(db, None, "mechanik"))
        .unwrap();
    assert_eq!(found, [wiki.page]);
    let found = wiki
        .test
        .read(|db| wiki_repo::pages_by_property(db, None, "fach", "Physik"))
        .unwrap();
    assert_eq!(found, [wiki.page]);
}

#[test]
fn a_page_is_opened_by_expert_and_title() {
    let wiki = wiki();
    wiki.save("Ein Satz.", None);
    let opened = wiki
        .test
        .read(|db| open_page_by_title(db, &wiki.world.env(), &Actor::User, "Physik", "Pendel"))
        .unwrap();
    assert_eq!(opened.page.id, wiki.page);
    let missing = wiki
        .test
        .read(|db| open_page_by_title(db, &wiki.world.env(), &Actor::User, "Physik", "Nirgends"));
    assert!(matches!(
        missing,
        Err(KbError::Store(StoreError::NotFound { what: "page", .. }))
    ));
}

#[test]
fn an_earlier_version_still_reads_with_its_link_after_the_link_is_removed() {
    let wiki = wiki();
    let first = wiki.save(&wiki.first_text(), None);
    let second = wiki.save("Ohne Verweis auf andere Seiten.", Some(first));

    let history = wiki
        .test
        .read(|db| page_history(db, &Actor::User, wiki.page))
        .unwrap();
    let ids: Vec<PageVersionId> = history.iter().map(|v| v.id).collect();
    assert_eq!(ids, [first, second]);
    assert!(history[0]
        .text
        .as_deref()
        .unwrap()
        .contains("[[Schwingung]]"));
    assert_eq!(history[1].parents, [first]);
    assert_eq!(history[1].reason, "edit");

    assert!(wiki.open(wiki.target).backlinks.is_empty());
    let links = wiki
        .test
        .read(|db| wiki_repo::links_of_version(db, first))
        .unwrap();
    assert_eq!(links.len(), 1);
}

#[test]
fn a_removed_version_stays_in_the_history_without_its_text() {
    let wiki = wiki();
    let first = wiki.save("Erste Fassung.", None);
    let second = wiki.save("Zweite Fassung.", Some(first));
    let third = wiki.save("Dritte Fassung.", Some(second));
    remove_permanently(
        &wiki.test,
        &wiki.world.env(),
        &Actor::User,
        second.as_uuid(),
        "Test",
    )
    .unwrap();

    let history = wiki
        .test
        .read(|db| page_history(db, &Actor::User, wiki.page))
        .unwrap();
    let ids: Vec<PageVersionId> = history.iter().map(|v| v.id).collect();
    assert_eq!(ids, [first, second, third]);
    assert_eq!(history[1].text, None);
    assert_eq!(history[1].parents, [first]);
    assert_eq!(history[2].parents, [second]);
}

#[test]
fn a_retired_claim_and_a_removed_source_are_shown_with_that_state_and_saving_is_not_blocked() {
    let wiki = wiki();
    let first = wiki.save(&wiki.first_text(), None);

    wiki.test
        .write(|tx| wiki_repo::set_claim_status(tx, wiki.pendulum, ClaimStatus::Retired))
        .unwrap();
    let cart_view = wiki
        .test
        .read(|db| brain_kb::view::claim_view(db, &wiki.world.env(), wiki.cart))
        .unwrap();
    let source_version = only_origin(&cart_view).version.id;
    remove_permanently(
        &wiki.test,
        &wiki.world.env(),
        &Actor::User,
        source_version.as_uuid(),
        "Test",
    )
    .unwrap();

    let opened = wiki.open(wiki.page);
    let head = &opened.heads[0];
    let ReferenceState::Present(retired) = &head.references[0].state else {
        panic!("present");
    };
    assert_eq!(retired.claim.status, ClaimStatus::Retired);
    let ReferenceState::Present(stripped) = &head.references[1].state else {
        panic!("present");
    };
    assert!(matches!(stripped.quotes[0], QuoteView::Removed(_)));
    // A retired claim no longer verifies its statement.
    assert_eq!(head.statements[0].mark, Mark::OwnNote);
    assert_eq!(head.statements[1].mark, Mark::Verified);

    wiki.save(&wiki.first_text(), Some(first));
}

#[test]
fn a_reference_to_a_claim_that_is_not_there_is_shown_as_missing_and_saves() {
    let wiki = wiki();
    let nowhere = ClaimId::new_random();
    wiki.save(&format!("Das stimmt {{{{claim:{nowhere}}}}}."), None);
    let head = &wiki.open(wiki.page).heads[0];
    assert!(matches!(head.references[0].state, ReferenceState::Missing));
    assert_eq!(head.statements[0].mark, Mark::OwnNote);
}

#[test]
fn an_embedded_claim_is_returned_as_its_card() {
    let wiki = wiki();
    wiki.save(&format!("Siehe ![[claim:{}]]\n", wiki.pendulum), None);
    let head = &wiki.open(wiki.page).heads[0];
    assert!(head.references[0].embed);
    assert!(matches!(
        &head.references[0].state,
        ReferenceState::Present(card) if card.claim.id == wiki.pendulum
    ));
}

#[test]
fn a_proposal_from_the_editor_makes_no_claim_and_no_reference_until_integrated() {
    // The editor proposes through the existing intake; a proposing agent's proposal is checked
    // and waits, so neither a claim nor a reference to one exists afterwards.
    let test = test_db();
    let world = World::new();
    let page = seed(&test);
    let first = save_page_text(
        &test,
        &world.env(),
        &Actor::User,
        page,
        "Das Pendel schwingt.",
        "edit",
        None,
    )
    .unwrap()
    .id;
    let outcome = propose(
        &test,
        &world.env(),
        &agent(AccessLevel::ReadPropose),
        pendulum(page),
    )
    .unwrap();
    assert_eq!(outcome.stage, Stage::Checked);
    assert_eq!(count(&test, "SELECT COUNT(*) FROM claim"), 0);
    let opened = test
        .read(|db| open_page(db, &world.env(), &Actor::User, page))
        .unwrap();
    let head = &opened.heads[0];
    assert_eq!(head.version.id, first);
    assert!(head.references.is_empty());
    assert_eq!(head.statements[0].mark, Mark::OwnNote);
}
