//! Saving and merging the prose of a page through the facade (Story 10, T153): refusals that
//! leave the previous version current, the prose index, forks and merges, and the rights of each
//! actor. No `ModelPort` exists in this file (FR-111).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::PageVersionId;
use brain_core::page_text::{MetadataError, PageTextError, MAX_TEXT_BYTES};
use brain_kb::error::KbError;
use brain_kb::page_text::{merge_page_text, open_page, page_history, save_page_text};
use brain_store::db::Transactions;
use brain_store::page_fts;
use brain_store::wiki_repo;
use common::page_wiki::{agent, assistant, wiki, Wiki};
use common::*;

#[test]
fn a_text_the_parser_refuses_leaves_the_previous_version_current() {
    let wiki = wiki();
    let first = wiki.save("Erst.", None);
    let long = "a".repeat(MAX_TEXT_BYTES + 1);
    let refused = [
        ("raw HTML", "Hallo <b>fett</b> da.".to_owned()),
        ("a text over 256 KiB", long),
        (
            "a nested property",
            "---\nouter:\n  inner: 1\n---\nText.".to_owned(),
        ),
    ];
    for (what, text) in refused {
        let error = save_page_text(
            &wiki.test,
            &wiki.world.env(),
            &Actor::User,
            wiki.page,
            &text,
            "edit",
            Some(first),
        )
        .unwrap_err();
        match (&error, what) {
            (KbError::PageText(PageTextError::RawHtml { .. }), "raw HTML") => {}
            (KbError::PageText(PageTextError::TooLong { .. }), "a text over 256 KiB") => {}
            (KbError::PageText(PageTextError::Metadata(MetadataError::Nested { .. })), _) => {}
            other => panic!("{what}: {other:?}"),
        }
    }
    assert_eq!(wiki.open(wiki.page).heads[0].version.id, first);
    assert_eq!(count(&wiki.test, "SELECT COUNT(*) FROM page_version"), 1);
}

#[test]
fn a_save_is_found_by_the_prose_index_and_names_its_author() {
    let wiki = wiki();
    let saved = save_page_text(
        &wiki.test,
        &wiki.world.env(),
        &assistant(),
        wiki.page,
        "Das Doppelpendel ist chaotisch.",
        "Entwurf",
        None,
    )
    .unwrap();
    assert!(matches!(saved.author, wiki_repo::Author::Model { .. }));
    let hits = wiki
        .test
        .read(|db| page_fts::search(db, DEVICE, "Doppelpendel", 10))
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page_id, wiki.page);
}

#[test]
fn two_versions_with_the_same_parent_are_a_conflict_that_a_merge_clears() {
    let wiki = wiki();
    let first = wiki.save("Ausgang.", None);
    let left = wiki.save("Links geändert.", Some(first));
    let right = wiki.save("Rechts geändert.", Some(first));

    let opened = wiki.open(wiki.page);
    assert!(opened.conflict);
    let mut heads: Vec<PageVersionId> = opened.heads.iter().map(|h| h.version.id).collect();
    heads.sort();
    let mut expected = [left, right];
    expected.sort();
    assert_eq!(heads, expected);

    // A save names one parent and cannot clear the conflict.
    wiki.save("Nur links weiter.", Some(left));
    assert!(wiki.open(wiki.page).conflict);

    let current: Vec<PageVersionId> = wiki
        .open(wiki.page)
        .heads
        .iter()
        .map(|h| h.version.id)
        .collect();
    // A merge must name every head, once.
    for named in [&current[..1], &[current[0], current[1], current[0]][..]] {
        let refused = merge_page_text(
            &wiki.test,
            &wiki.world.env(),
            &Actor::User,
            wiki.page,
            "Zusammen.",
            named,
        );
        assert!(matches!(refused, Err(KbError::Invalid(_))), "{refused:?}");
    }
    let merged = merge_page_text(
        &wiki.test,
        &wiki.world.env(),
        &Actor::User,
        wiki.page,
        "Zusammen.",
        &current,
    )
    .unwrap();
    let opened = wiki.open(wiki.page);
    assert!(!opened.conflict);
    assert_eq!(opened.heads[0].version.id, merged.id);
    let mut parents = merged.parents.clone();
    parents.sort();
    let mut expected = current.clone();
    expected.sort();
    assert_eq!(parents, expected);

    // Nothing was lost: every earlier version still reads.
    let history = wiki
        .test
        .read(|db| page_history(db, &Actor::User, wiki.page))
        .unwrap();
    assert_eq!(history.len(), 5);

    // With no conflict left there is nothing to merge.
    let nothing = merge_page_text(
        &wiki.test,
        &wiki.world.env(),
        &Actor::User,
        wiki.page,
        "Nochmal.",
        &[merged.id],
    );
    assert!(matches!(nothing, Err(KbError::Invalid(_))));
}

#[test]
fn the_rights_of_each_actor_follow_the_contract() {
    let wiki = wiki();
    let first = wiki.save("Ausgang.", None);
    let left = wiki.save("Links.", Some(first));
    let right = wiki.save("Rechts.", Some(first));
    let reader = agent(AccessLevel::Read);

    // An agent at level read opens, reads the history and the links, but cannot save or merge.
    let env = wiki.world.env();
    wiki.test
        .read(|db| open_page(db, &env, &reader, wiki.page))
        .unwrap();
    wiki.test
        .read(|db| page_history(db, &reader, wiki.page))
        .unwrap();
    let denied = |result: Result<_, KbError>| {
        assert!(
            matches!(result, Err(KbError::NotAllowed { actor: "agent", .. })),
            "{result:?}"
        );
    };
    for level in [AccessLevel::Read, AccessLevel::ReadPropose] {
        let actor = agent(level);
        denied(
            save_page_text(
                &wiki.test,
                &env,
                &actor,
                wiki.page,
                "Text.",
                "x",
                Some(left),
            )
            .map(|_| ()),
        );
        denied(
            merge_page_text(&wiki.test, &env, &actor, wiki.page, "Text.", &[left, right])
                .map(|_| ()),
        );
    }
    // The assistant saves but never merges.
    save_page_text(
        &wiki.test,
        &env,
        &assistant(),
        wiki.page,
        "Mehr.",
        "x",
        Some(left),
    )
    .unwrap();
    let refused = merge_page_text(
        &wiki.test,
        &env,
        &assistant(),
        wiki.page,
        "Text.",
        &[left, right],
    );
    assert!(matches!(
        refused,
        Err(KbError::NotAllowed {
            actor: "assistant",
            ..
        })
    ));
    assert_eq!(count(&wiki.test, "SELECT COUNT(*) FROM page_version"), 4);
}

#[test]
fn a_page_with_versions_needs_a_parent_and_a_parent_must_belong_to_the_page() {
    let wiki = wiki();
    let first = wiki.save("Ausgang.", None);
    let other = version_of_the_target(&wiki);
    for parent in [None, Some(other)] {
        let refused = save_page_text(
            &wiki.test,
            &wiki.world.env(),
            &Actor::User,
            wiki.page,
            "Weiter.",
            "edit",
            parent,
        );
        assert!(matches!(refused, Err(KbError::Store(_))), "{refused:?}");
    }
    assert_eq!(wiki.open(wiki.page).heads[0].version.id, first);
}

/// A version of the other page.
fn version_of_the_target(wiki: &Wiki) -> PageVersionId {
    save_page_text(
        &wiki.test,
        &wiki.world.env(),
        &Actor::User,
        wiki.target,
        "Anderswo.",
        "edit",
        None,
    )
    .unwrap()
    .id
}

#[test]
fn the_facade_has_no_model_and_does_not_depend_on_the_runner() {
    let manifest = include_str!("../Cargo.toml");
    assert!(!manifest.contains("brain-run"));
}
