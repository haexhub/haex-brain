//! What each level of an agent may do (T126, FR-090, FR-091, SC-036): level `off` gets nothing,
//! `read` reads and cannot propose, `read_propose` proposes and sees only its own proposals, and
//! no agent rates, removes, keeps a full copy, creates or edits a page, or integrates. A caller
//! the host does not know is an agent at level `off`. Reads and refused attempts are not
//! recorded: the wiki records proposals, with their actor, and nothing else is kept.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::credibility::Level;
use brain_core::ids::{ClaimId, PageId, QuoteId, SourceId};
use brain_core::ports_fakes::FakeActors;
use brain_kb::actor::resolve_actor;
use brain_kb::full_copy::keep_full_copy;
use brain_kb::page_search::{ask_with_prose, find_pages, search_with_prose, PageFilter};
use brain_kb::page_text::{open_page, page_history, save_page_text};
use brain_kb::pages::add_page;
use brain_kb::proposals::proposals;
use brain_kb::propose::propose;
use brain_kb::ratings::rate_source;
use brain_kb::read::{ask, quote_origin, search, where_from, Query};
use brain_kb::recheck::recheck_quote;
use brain_kb::removal::remove_permanently;
use brain_kb::sources::add_source;
use brain_kb::view::Warning;
use brain_kb::{KbError, KbResult};
use brain_store::db::{CrdtTransaction, Reader, Transactions};
use brain_store::wiki_repo::{PageKind, Recorded};
use brain_store::StoreError;
use common::*;
use uuid::Uuid;

fn agent(level: AccessLevel) -> Actor {
    Actor::agent("helfer", level).unwrap()
}

fn refused<T>(result: KbResult<T>) -> bool {
    match result {
        Ok(_) => false,
        Err(KbError::NotAllowed { .. }) => true,
        Err(error) => panic!("unexpected error from a permission check: {error}"),
    }
}

struct Fixture {
    test: TestDb,
    world: World,
    page: PageId,
    claim: ClaimId,
    quote: QuoteId,
    source: SourceId,
    version: Uuid,
}

fn fixture() -> Fixture {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let origin = only_origin(&view);
    let (quote, source) = (origin.quote.id, origin.source.id);
    // A second source, so that removing its version leaves the other operations their target.
    let other = integrate(&test, &world, cart(&world, page));
    let version = test
        .read(|db| where_from(db, &world.env(), &Actor::User, other))
        .map(|view| only_origin(&view).version.id.as_uuid())
        .unwrap();
    Fixture {
        test,
        world,
        page,
        claim,
        quote,
        source,
        version,
    }
}

/// Every operation of the facade that takes an actor, with whether the actor was refused.
fn refusals(f: &Fixture, actor: &Actor) -> Vec<(&'static str, bool)> {
    let (test, env) = (&f.test, f.world.env());
    let query = Query::Terms("Masse".into());
    let filter = PageFilter {
        tag: Some("physik"),
        ..PageFilter::default()
    };
    vec![
        ("ask", refused(ask(test, &env, actor, "Masse", None))),
        (
            "search",
            refused(test.read(|db| search(db, &env, actor, &query, None))),
        ),
        (
            "where_from",
            refused(test.read(|db| where_from(db, &env, actor, f.claim))),
        ),
        (
            "quote_origin",
            refused(test.read(|db| quote_origin(db, &env, actor, f.quote))),
        ),
        (
            "recheck_quote",
            refused(recheck_quote(test, &env, actor, f.quote)),
        ),
        (
            "open_page",
            refused(test.read(|db| open_page(db, &env, actor, f.page))),
        ),
        (
            "page_history",
            refused(test.read(|db| page_history(db, actor, f.page))),
        ),
        (
            "find_pages",
            refused(test.read(|db| find_pages(db, &env, actor, filter))),
        ),
        (
            "ask_with_prose",
            refused(ask_with_prose(test, &env, actor, "Masse", None)),
        ),
        (
            "search_with_prose",
            refused(test.read(|db| search_with_prose(db, &env, actor, &query, None))),
        ),
        (
            "propose",
            refused(propose(test, &env, actor, pendulum(f.page))),
        ),
        (
            "proposals",
            refused(test.read(|db| proposals(db, actor, None))),
        ),
        (
            "add_source",
            refused(add_source(test, &env, actor, &text_source(LOCATOR))),
        ),
        (
            "rate_source",
            refused(test.write(|tx| {
                rate_source(tx, &env, actor, f.source, Level::High, &["x".to_owned()])
            })),
        ),
        (
            "remove_permanently",
            refused(remove_permanently(test, &env, actor, f.version, "x")),
        ),
        (
            "keep_full_copy",
            refused(keep_full_copy(test, &env, actor, f.source)),
        ),
        (
            "add_page",
            refused(test.write(|tx| add_page(tx, actor, "Physik", "Neu", PageKind::Concept))),
        ),
        (
            "save_page_text",
            refused(save_page_text(test, &env, actor, f.page, "Text", "x", None)),
        ),
    ]
}

const READS: [&str; 9] = [
    "ask",
    "search",
    "where_from",
    "quote_origin",
    "open_page",
    "page_history",
    "find_pages",
    "ask_with_prose",
    "search_with_prose",
];
const PROPOSES: [&str; 4] = ["propose", "proposals", "add_source", "recheck_quote"];

fn refused_names(f: &Fixture, actor: &Actor) -> Vec<&'static str> {
    refusals(f, actor)
        .into_iter()
        .filter_map(|(name, refused)| refused.then_some(name))
        .collect()
}

#[test]
fn an_agent_at_level_off_is_refused_every_operation() {
    let f = fixture();
    let all: Vec<&str> = refusals(&f, &agent(AccessLevel::Off))
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(refused_names(&f, &agent(AccessLevel::Off)), all);
}

#[test]
fn an_agent_at_level_read_reads_and_cannot_propose() {
    let f = fixture();
    let refused = refused_names(&f, &agent(AccessLevel::Read));
    for name in READS {
        assert!(!refused.contains(&name), "{name} must be allowed");
    }
    for name in PROPOSES {
        assert!(refused.contains(&name), "{name} must be refused");
    }
}

/// A database that fails the test as soon as anything wants to write.
struct NoWrites<'a>(&'a TestDb);

impl Transactions for NoWrites<'_> {
    fn read<R, E>(&self, f: impl FnOnce(&mut Reader<'_, '_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        self.0.read(f)
    }

    fn write<R, E>(&self, _: impl FnOnce(&mut CrdtTransaction<'_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        panic!("an agent at level read must not write")
    }
}

#[test]
fn an_agent_at_level_read_neither_writes_nor_fetches_for_an_expired_claim() {
    let f = fixture();
    f.world.advance_days(731);
    let (db, env, actor) = (NoWrites(&f.test), f.world.env(), agent(AccessLevel::Read));
    let fetches = f.world.fetch.calls().len();

    let answer = ask(&db, &env, &actor, "Masse", None).unwrap();
    assert!(!answer.claims.is_empty());
    for view in &answer.claims {
        assert!(matches!(view.warnings[..], [Warning::Expired { .. }]));
    }
    ask_with_prose(&db, &env, &actor, "Masse", None).unwrap();
    assert!(refused(recheck_quote(&db, &env, &actor, f.quote)));
    assert_eq!(f.world.fetch.calls().len(), fetches);

    // The same question of the user does revalidate, so the claim was due.
    ask(&f.test, &env, &Actor::User, "Masse", None).unwrap();
    assert!(f.world.fetch.calls().len() > fetches);
}

#[test]
fn an_agent_at_level_read_propose_reads_and_proposes_but_nothing_else() {
    let f = fixture();
    let refused = refused_names(&f, &agent(AccessLevel::ReadPropose));
    assert_eq!(
        refused,
        vec![
            "rate_source",
            "remove_permanently",
            "keep_full_copy",
            "add_page",
            "save_page_text"
        ],
        "no agent rates, removes, keeps a full copy, creates or edits a page"
    );
}

#[test]
fn the_user_may_do_everything_that_is_listed() {
    let f = fixture();
    assert!(refused_names(&f, &Actor::User).is_empty());
}

#[test]
fn a_refused_agent_changes_nothing_in_the_wiki() {
    let f = fixture();
    let tables = [
        "claim",
        "proposal",
        "credibility_rating",
        "removed_content",
        "source",
        "page",
        "page_version",
    ];
    let counts = |f: &Fixture| -> Vec<i64> {
        tables
            .iter()
            .map(|table| count(&f.test, &format!("SELECT count(*) FROM {table}")))
            .collect()
    };
    let before = counts(&f);
    refusals(&f, &agent(AccessLevel::Off));
    assert_eq!(counts(&f), before);
}

#[test]
fn an_agent_at_level_read_propose_proposes_and_the_wiki_names_it_as_the_actor() {
    let f = fixture();
    let helper = agent(AccessLevel::ReadPropose);
    let outcome = propose(&f.test, &f.world.env(), &helper, pendulum(f.page)).unwrap();
    assert!(
        !matches!(outcome.recorded, Recorded::NewClaim(_)),
        "an agent's proposal is never integrated directly"
    );
    let own = f.test.read(|db| proposals(db, &helper, None)).unwrap();
    assert_eq!(own.len(), 1);
    assert_eq!(
        count(
            &f.test,
            "SELECT count(*) FROM proposal WHERE actor_kind = 'agent' AND actor_ref = 'helfer' \
             AND actor_level = 'read_propose'"
        ),
        1
    );
    let other = Actor::agent("anderer", AccessLevel::ReadPropose).unwrap();
    assert!(f
        .test
        .read(|db| proposals(db, &other, None))
        .unwrap()
        .is_empty());
}

#[test]
fn a_caller_the_host_does_not_know_is_an_agent_at_level_off() {
    let actors = FakeActors::new();
    actors.register("bekannt", agent(AccessLevel::Read));
    assert_eq!(
        resolve_actor(&actors, "bekannt").unwrap(),
        agent(AccessLevel::Read)
    );
    let stranger = resolve_actor(&actors, "fremd").unwrap();
    assert_eq!(
        stranger,
        Actor::Agent {
            name: "fremd".into(),
            level: AccessLevel::Off
        }
    );
    let f = fixture();
    assert!(refused(ask(
        &f.test,
        &f.world.env(),
        &stranger,
        "Masse",
        None
    )));
}

#[test]
fn a_caller_without_a_name_is_refused_and_not_resolved() {
    let actors = FakeActors::new();
    assert!(matches!(
        resolve_actor(&actors, "  "),
        Err(KbError::Invalid(_))
    ));
}
