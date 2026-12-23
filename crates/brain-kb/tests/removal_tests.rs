//! Permanent removal from the history (T063x, FR-061, FR-090): the user's owner action leaves a
//! removed marker in place of the content; an agent, the assistant and a removal without a reason
//! are refused before anything is written. The confirmation is the host's (haex-vault T068a).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::{ClaimId, ModelIdentityId, PageId, PageVersionId};
use brain_core::page_text::parse;
use brain_core::ports::Timestamp;
use brain_kb::json::claim_json;
use brain_kb::read::where_from;
use brain_kb::removal::{removal_target, remove_permanently};
use brain_kb::KbError;
use brain_store::db::Transactions;
use brain_store::history_removal::RemovalTarget;
use brain_store::wiki_repo::{self, Author, NewPageVersion};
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

/// Appends a version of `page` with `text`, a child of `parent`.
fn page_version(test: &TestDb, page: PageId, n: u128, parent: Option<u128>, text: &str) -> Uuid {
    let rules = &vocabulary().language("de").unwrap().sentences;
    let parsed = parse(text, rules).unwrap();
    let parents: Vec<PageVersionId> = parent
        .iter()
        .map(|p| PageVersionId::from_uuid(Uuid::from_u128(*p)))
        .collect();
    test.write(|tx| {
        wiki_repo::append_page_version(
            tx,
            &NewPageVersion {
                id: PageVersionId::from_uuid(Uuid::from_u128(n)),
                page_id: page,
                parents: &parents,
                text,
                parsed: &parsed,
                author: Author::User,
                reason: "edit",
                at: Timestamp::from_unix_seconds(1_000_000 + n as i64),
            },
        )
    })
    .unwrap();
    Uuid::from_u128(n)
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
