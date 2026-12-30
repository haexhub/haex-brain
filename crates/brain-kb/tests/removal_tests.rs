//! Permanent removal from the history (T063x, FR-061, FR-090): the user's owner action leaves a
//! removed marker in place of the content; an agent, the assistant and a removal without a reason
//! are refused before anything is written. The confirmation is the host's (haex-vault T068a).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::{ClaimId, ModelIdentityId};
use brain_kb::full_copy::keep_full_copy;
use brain_kb::json::claim_json;
use brain_kb::read::where_from;
use brain_kb::removal::{
    removable_versions, removal_target, remove_permanently, remove_version_as_named,
};
use brain_kb::KbError;
use brain_store::db::{Query, Transactions};
use brain_store::history_removal::{NamedVersion, RemovalTarget};
use common::*;
use uuid::Uuid;

/// Integrates the pendulum claim and returns it with the id of its source version.
fn claim_and_version(test: &TestDb, world: &World) -> (ClaimId, Uuid) {
    let page = seed(test);
    let claim = integrate(test, world, pendulum(page));
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let version = view.origins().next().unwrap().version.id;
    (claim, version.as_uuid())
}

fn quote_json(test: &TestDb, world: &World, claim: ClaimId) -> serde_json::Value {
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    claim_json(&view)["quotes"][0].clone()
}

#[test]
fn a_removal_leaves_a_removed_marker_on_the_claim_and_cannot_be_repeated() {
    let (test, world) = (test_db(), World::new());
    let (claim, version) = claim_and_version(&test, &world);
    assert!(matches!(
        test.read(|db| removal_target(db, &Actor::User, version)).unwrap(),
        RemovalTarget::SourceVersion(id) if id.as_uuid() == version
    ));
    let outcome = remove_permanently(&test, &world.env(), &Actor::User, version, "Test").unwrap();
    assert!(outcome.removed.iter().any(|m| m.id == version.to_string()));
    assert_eq!(
        quote_json(&test, &world, claim)["removed"]["reason"],
        "Test"
    );

    let again = remove_permanently(&test, &world.env(), &Actor::User, version, "Test").unwrap_err();
    assert!(
        matches!(&again, KbError::Invalid(why) if why.contains("was removed on")),
        "{again:?}"
    );
}

#[test]
fn an_agent_and_the_assistant_are_refused_and_nothing_is_written() {
    let (test, world) = (test_db(), World::new());
    let (claim, version) = claim_and_version(&test, &world);
    let assistant = Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(7)),
    };
    let agent = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    for actor in [assistant, agent] {
        let refused = remove_permanently(&test, &world.env(), &actor, version, "Test");
        assert!(
            matches!(refused, Err(KbError::NotAllowed { .. })),
            "{refused:?}"
        );
        let refused = test.read(|db| removal_target(db, &actor, version));
        assert!(
            matches!(refused, Err(KbError::NotAllowed { .. })),
            "{refused:?}"
        );
        let refused = test.read(|db| removable_versions(db, &actor));
        assert!(
            matches!(refused, Err(KbError::NotAllowed { .. })),
            "{refused:?}"
        );
    }
    assert_eq!(count(&test, "SELECT count(*) FROM removed_content"), 0);
    assert_eq!(quote_json(&test, &world, claim)["text"], QUOTE);
}

#[test]
fn a_removal_without_a_reason_is_refused_and_nothing_is_written() {
    let (test, world) = (test_db(), World::new());
    let (claim, version) = claim_and_version(&test, &world);
    for blank in ["", "  "] {
        let refused = remove_permanently(&test, &world.env(), &Actor::User, version, blank);
        assert!(matches!(refused, Err(KbError::Invalid(_))), "{refused:?}");
    }
    assert_eq!(count(&test, "SELECT count(*) FROM removed_content"), 0);
    assert_eq!(quote_json(&test, &world, claim)["text"], QUOTE);
}

#[test]
fn an_id_that_names_a_page_version_is_removed_as_one_and_a_head_is_refused() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let first = page_version(&test, page, 5_001, None, "Alt #alt.");
    let head = page_version(&test, page, 5_002, Some(5_001), "Neu.");

    assert!(matches!(
        test.read(|db| removal_target(db, &Actor::User, first)).unwrap(),
        RemovalTarget::PageVersion(id) if id.as_uuid() == first
    ));
    let refused = remove_permanently(&test, &world.env(), &Actor::User, head, "Test");
    assert!(
        matches!(
            refused,
            Err(KbError::Store(brain_store::StoreError::Invalid {
                field: "target",
                ..
            }))
        ),
        "{refused:?}"
    );
    assert_eq!(count(&test, "SELECT count(*) FROM removed_content"), 0);

    let outcome = remove_permanently(&test, &world.env(), &Actor::User, first, "Test").unwrap();
    assert_eq!(outcome.removed.len(), 1);
    assert_eq!(outcome.removed[0].kind, "page_version");
    assert_eq!(count(&test, "SELECT count(*) FROM page_version_tag"), 0);

    let again = remove_permanently(&test, &world.env(), &Actor::User, first, "Test").unwrap_err();
    assert!(
        matches!(&again, KbError::Invalid(why) if why.contains("was removed on")),
        "{again:?}"
    );
}

#[test]
fn the_listing_names_what_a_removal_takes_and_drops_a_removed_version() {
    let (test, world) = (test_db(), World::new());
    let (_, version) = claim_and_version(&test, &world);
    let listed = test
        .read(|db| removable_versions(db, &Actor::User))
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version.as_uuid(), version);
    assert_eq!(listed[0].locator, LOCATOR);
    assert_eq!((listed[0].quotes, listed[0].full_copy), (1, false));

    keep_full_copy(&test, &world.env(), &Actor::User, listed[0].source_id).unwrap();
    let listed = test
        .read(|db| removable_versions(db, &Actor::User))
        .unwrap();
    assert!(listed[0].full_copy, "{listed:?}");

    remove_permanently(&test, &world.env(), &Actor::User, version, "Test").unwrap();
    let listed = test
        .read(|db| removable_versions(db, &Actor::User))
        .unwrap();
    assert!(listed.is_empty(), "{listed:?}");
}

/// A removal that arrived by sync, before this device applied it: the rows are still there.
#[test]
fn the_listing_leaves_out_what_is_recorded_as_removed_but_not_yet_applied() {
    let (test, world) = (test_db(), World::new());
    let (_, version) = claim_and_version(&test, &world);
    let record = |kind: &str, id: String| {
        test.write(|tx| -> brain_store::StoreResult<usize> {
            Ok(tx.execute(
                "INSERT INTO removed_content (id, kind, removed_at, reason)
                 VALUES (?1, ?2, '2026-01-01T00:00:00Z', 'Test')",
                rusqlite::params![id, kind],
            )?)
        })
        .unwrap();
    };
    let quote: String = test
        .read(|db| db.query_row("SELECT id FROM quote", &[], |row| row.get(0)))
        .unwrap()
        .unwrap();
    record("quote", quote);
    let listed = test
        .read(|db| removable_versions(db, &Actor::User))
        .unwrap();
    assert_eq!(listed[0].quotes, 0);

    record("source_version", version.to_string());
    let listed = test
        .read(|db| removable_versions(db, &Actor::User))
        .unwrap();
    assert!(listed.is_empty(), "{listed:?}");
}

#[test]
fn a_version_that_holds_something_else_than_named_stays_untouched() {
    let (test, world) = (test_db(), World::new());
    let (claim, version) = claim_and_version(&test, &world);
    let source = test
        .read(|db| removable_versions(db, &Actor::User))
        .unwrap()[0]
        .source_id;
    let named = NamedVersion {
        quotes: 1,
        full_copy: false,
    };
    let remove = |named| {
        remove_version_as_named(&test, &world.env(), &Actor::User, version, "Test", named).unwrap()
    };
    // A full copy made after the confirmation was shown.
    keep_full_copy(&test, &world.env(), &Actor::User, source).unwrap();
    assert!(remove(named).is_none());
    let too_few = NamedVersion {
        quotes: 0,
        full_copy: true,
    };
    assert!(remove(too_few).is_none());
    assert_eq!(count(&test, "SELECT count(*) FROM removed_content"), 0);
    assert_eq!(count(&test, "SELECT count(*) FROM full_copy"), 1);
    assert_eq!(quote_json(&test, &world, claim)["text"], QUOTE);

    let now = NamedVersion {
        quotes: 1,
        full_copy: true,
    };
    assert!(remove(now).is_some());
    assert!(remove(now).is_none(), "gone");
}
