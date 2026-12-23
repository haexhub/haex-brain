//! A fetch runs with no transaction open (T063v, research R17): a fake `FetchPort` writes through
//! the same database on another thread while it fetches and waits for that write with a deadline,
//! so a read view or write held during the fetch fails the test instead of hanging it. Every
//! operation that fetches is covered. A source added meanwhile under another id is reported as
//! changed while fetching; a version recorded meanwhile is the same row.

mod common;

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use brain_core::actor::Actor;
use brain_core::ids::{QuoteId, RepositoryPath, SourceId};
use brain_core::package::license::LicenseStatus;
use brain_core::ports::{FetchPort, Fetched, PortResult};
use brain_core::ports_fakes::ScriptedFetch;
use brain_kb::full_copy::{add_source_keeping_full_copy, keep_full_copy, FullCopyOutcome};
use brain_kb::propose::propose;
use brain_kb::read::ask;
use brain_kb::recheck::{recheck_quote, Revalidation};
use brain_kb::sources::add_source;
use brain_kb::{Env, KbError};
use brain_store::db::Transactions;
use brain_store::source_repo::{self, NewSource, SourceKind, SourceType};
use brain_store::StoreError;
use common::*;
use haex_crdt::Database;
use uuid::Uuid;

/// How long the write from another thread may take before the test calls a transaction held.
const DEADLINE: Duration = Duration::from_secs(5);

const CHANGED: &str = "Vorwort.\n\nAnders.";

/// Answers as the scripted fetch does, after `meanwhile` wrote through the same database on
/// another thread within [`DEADLINE`].
struct WritingFetch<'a> {
    inner: &'a ScriptedFetch,
    db: Database,
    meanwhile: fn(&Database),
    fetches: Cell<usize>,
    writers: RefCell<Vec<thread::JoinHandle<()>>>,
}

impl WritingFetch<'_> {
    fn write_meanwhile(&self) {
        self.fetches.set(self.fetches.get() + 1);
        let (db, meanwhile) = (self.db.clone(), self.meanwhile);
        let (done, finished) = mpsc::channel();
        let writer = thread::spawn(move || {
            meanwhile(&db);
            let _ = done.send(());
        });
        self.writers.borrow_mut().push(writer);
        match finished.recv_timeout(DEADLINE) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) => panic!("a transaction is held during the fetch"),
            Err(RecvTimeoutError::Disconnected) => panic!("the write during the fetch failed"),
        }
    }
}

/// Waits for every write it started, also one that a held transaction kept waiting until the test
/// failed: that write runs once the transaction ends, and left running it could write and close the
/// last connection of the database while the process exits and tears down SQLCipher's crypto
/// provider, which crashes the test binary.
impl Drop for WritingFetch<'_> {
    fn drop(&mut self) {
        for writer in self.writers.get_mut().drain(..) {
            let _ = writer.join();
        }
    }
}

impl FetchPort for WritingFetch<'_> {
    fn fetch(&self, locator: &str) -> PortResult<Fetched> {
        self.write_meanwhile();
        self.inner.fetch(locator)
    }

    fn list_revisions(&self, locator: &str) -> PortResult<Vec<String>> {
        self.write_meanwhile();
        self.inner.list_revisions(locator)
    }

    fn fetch_file_at_revision(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
    ) -> PortResult<Fetched> {
        self.write_meanwhile();
        self.inner
            .fetch_file_at_revision(repository, revision, path)
    }
}

fn writing<'a>(test: &TestDb, world: &'a World, meanwhile: fn(&Database)) -> WritingFetch<'a> {
    WritingFetch {
        inner: &world.fetch,
        db: test.db.clone(),
        meanwhile,
        fetches: Cell::new(0),
        writers: RefCell::new(Vec::new()),
    }
}

/// Registers one more device: a write no operation under test reads.
fn register_device(db: &Database) {
    Transactions::write(db, |tx| -> Result<(), StoreError> {
        tx.execute(
            "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
            &[&Uuid::new_v4().to_string()],
        )?;
        Ok(())
    })
    .unwrap();
}

/// Another device's source for the pendulum's locator, under an id of its own.
fn add_same_locator(db: &Database) {
    add_locator_under(db, SourceId::new_random());
}

/// Another device's source for the pendulum's locator, under an id that sorts after every other,
/// so the first source found for the locator stays the one known before the fetch.
fn add_same_locator_after(db: &Database) {
    add_locator_under(db, SourceId::from_uuid(Uuid::from_u128(u128::MAX)));
}

fn add_locator_under(db: &Database, id: SourceId) {
    Transactions::write(db, |tx| {
        source_repo::add_source(
            tx,
            &NewSource {
                id,
                locator: LOCATOR,
                kind: SourceKind::Primary,
                ty: SourceType::TextFile,
                publisher_id: None,
                license: &LicenseStatus::Unknown,
                license_text_ref: None,
                keep_full_copy: false,
            },
        )
    })
    .unwrap();
}

/// The changed pendulum text, fetched and recorded by another caller.
fn record_changed_version(db: &Database) {
    let world = World::new();
    world.serve(LOCATOR, CHANGED);
    add_source(db, &world.env(), &Actor::User, &text_source(LOCATOR)).unwrap();
}

/// The pendulum claim proposed by the user; returns its quote.
fn integrated_quote(test: &TestDb, world: &World) -> QuoteId {
    let page = seed(test);
    let outcome = propose(test, &world.env(), &Actor::User, pendulum(page)).unwrap();
    new_claim(&outcome);
    outcome.quotes[0]
}

#[test]
#[should_panic(expected = "a transaction is held during the fetch")]
fn a_transaction_held_during_the_fetch_fails_the_test() {
    let (test, world) = (test_db(), World::new());
    let fetch = writing(&test, &world, register_device);
    test.read(|_| -> Result<(), StoreError> {
        let _ = fetch.fetch(LOCATOR);
        Ok(())
    })
    .unwrap();
}

#[test]
fn add_source_holds_no_transaction_while_fetching() {
    let (test, world) = (test_db(), World::new());
    let fetch = writing(&test, &world, register_device);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    add_source(&test, &env, &Actor::User, &text_source(LOCATOR)).unwrap();
    assert_eq!(fetch.fetches.get(), 1);
    assert_eq!(test.rows("source_version"), 1);
}

#[test]
fn add_source_keeping_full_copy_holds_no_transaction_while_fetching() {
    let (test, world) = (test_db(), World::new());
    let fetch = writing(&test, &world, register_device);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    let kept = add_source_keeping_full_copy(&test, &env, &Actor::User, &text_source(LOCATOR));
    assert!(matches!(
        kept.unwrap().outcome,
        FullCopyOutcome::Kept { .. }
    ));
    assert_eq!(fetch.fetches.get(), 1);
}

#[test]
fn keep_full_copy_holds_no_transaction_while_fetching() {
    let (test, world) = (test_db(), World::new());
    let source = add_source(&test, &world.env(), &Actor::User, &text_source(LOCATOR))
        .unwrap()
        .source
        .id;
    let fetch = writing(&test, &world, register_device);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    let kept = keep_full_copy(&test, &env, &Actor::User, source).unwrap();
    assert!(matches!(kept.outcome, FullCopyOutcome::Kept { .. }));
    assert_eq!(fetch.fetches.get(), 1);
}

#[test]
fn recheck_quote_holds_no_transaction_while_fetching() {
    let (test, world) = (test_db(), World::new());
    let quote = integrated_quote(&test, &world);
    let fetch = writing(&test, &world, register_device);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    let checked = recheck_quote(&test, &env, &Actor::User, quote).unwrap();
    assert!(matches!(checked, Revalidation::Checked(_)));
    assert_eq!(fetch.fetches.get(), 1);
}

#[test]
fn ask_holds_no_transaction_while_it_rechecks_an_expired_claim() {
    let (test, world) = (test_db(), World::new());
    integrated_quote(&test, &world);
    world.advance_days(731);
    let fetch = writing(&test, &world, register_device);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    let answer = ask(&test, &env, &Actor::User, "Masse Pendel", None).unwrap();
    assert_eq!(answer.claims.len(), 1);
    assert_eq!(
        fetch.fetches.get(),
        1,
        "the expired claim was fetched again"
    );
}

#[test]
fn propose_from_a_known_source_holds_no_transaction_while_fetching() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    integrate(&test, &world, pendulum(page));
    let checks = test.rows("quote_check");
    let fetch = writing(&test, &world, register_device);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    propose(&test, &env, &Actor::User, pendulum(page)).unwrap();
    assert_eq!(fetch.fetches.get(), 1);
    assert!(
        test.rows("quote_check") > checks,
        "the earlier quote of the known source was checked against this fetch"
    );
}

#[test]
fn a_source_added_under_another_id_while_fetching_is_reported_and_nothing_is_recorded() {
    let (test, world) = (test_db(), World::new());
    let fetch = writing(&test, &world, add_same_locator);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    let error = add_source(&test, &env, &Actor::User, &text_source(LOCATOR)).unwrap_err();
    assert!(
        matches!(&error, KbError::ChangedWhileFetching { locator } if locator == LOCATOR),
        "{error:?}"
    );
    assert!(error.to_string().contains("run it again"), "{error}");
    assert_eq!(
        (test.rows("source"), test.rows("source_version")),
        (1, 0),
        "only the other device's source is stored"
    );
}

#[test]
fn a_second_source_added_for_a_known_locator_while_fetching_is_reported() {
    let (test, world) = (test_db(), World::new());
    add_source(&test, &world.env(), &Actor::User, &text_source(LOCATOR)).unwrap();
    let fetch = writing(&test, &world, add_same_locator_after);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    let error = add_source(&test, &env, &Actor::User, &text_source(LOCATOR)).unwrap_err();
    assert!(
        matches!(&error, KbError::ChangedWhileFetching { locator } if locator == LOCATOR),
        "{error:?}"
    );
    assert_eq!(
        (test.rows("source"), test.rows("source_version")),
        (2, 1),
        "the refetch records nothing"
    );
}

#[test]
fn a_version_recorded_while_fetching_is_the_same_row() {
    let (test, world) = (test_db(), World::new());
    let source = add_source(&test, &world.env(), &Actor::User, &text_source(LOCATOR))
        .unwrap()
        .source
        .id;
    world.serve(LOCATOR, CHANGED);
    let fetch = writing(&test, &world, record_changed_version);
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    let fetched = add_source(&test, &env, &Actor::User, &text_source(LOCATOR)).unwrap();
    assert_eq!(fetched.source.id, source);
    assert!(!fetched.new_version, "the other caller recorded it first");
    assert_eq!((test.rows("source"), test.rows("source_version")), (1, 2));
}
