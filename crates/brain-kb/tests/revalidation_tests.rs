//! The fetches and marks of revalidating claims: a question fetches a source once, one claim
//! that cannot be checked does not cost the answer (FR-049), and a successful check lifts the
//! `recheck` mark whoever asked for it (FR-097).

mod common;

use std::cell::Cell;

use brain_core::actor::Actor;
use brain_core::error::PortError;
use brain_core::ids::{ClaimId, QuoteId, RepositoryPath};
use brain_core::ports::{FetchPort, Fetched, PermitPort, PortResult};
use brain_kb::propose::QuoteInput;
use brain_kb::read::{ask, where_from};
use brain_kb::recheck::recheck_quote;
use brain_kb::view::Warning;
use brain_kb::{upkeep, Env};
use brain_store::db::Transactions;
use common::*;

const COPY: &str = "notes/abschrift.txt";

fn quotes(test: &TestDb, world: &World, claim: ClaimId) -> Vec<QuoteId> {
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    view.origins().map(|origin| origin.quote.id).collect()
}

fn recheck(test: &TestDb, world: &World, quote: QuoteId) {
    recheck_quote(test, &world.env(), &Actor::User, quote).unwrap();
}

#[test]
fn a_question_fetches_a_source_that_fails_once_for_all_its_expired_claims() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    integrate(&test, &world, pendulum(page));
    integrate(&test, &world, length(page));
    world.advance_days(731);
    // A check that verifies nothing leaves every claim expired, so each would ask for its own.
    world.fetch.fail(
        LOCATOR,
        PortError::NotFound {
            port: "FetchPort",
            what: LOCATOR.into(),
        },
    );
    let (fetches, checks) = (
        world.fetch.calls().len(),
        count(&test, "SELECT count(*) FROM quote_check"),
    );

    let answer = ask(&test, &world.env(), &Actor::User, "Pendel", None).unwrap();
    assert_eq!(answer.claims.len(), 2);
    for view in &answer.claims {
        assert!(matches!(view.warnings[..], [Warning::Expired { .. }]));
    }
    assert_eq!(world.fetch.calls().len(), fetches + 1);
    let quotes = count(&test, "SELECT count(*) FROM quote");
    assert_eq!(
        count(&test, "SELECT count(*) FROM quote_check"),
        checks + quotes,
        "one check per quote"
    );
}

/// Answers for `LOCATOR` with a repository commit, which no text file is read from.
struct AnswersWithCommit<'a> {
    fetch: &'a dyn FetchPort,
    calls: Cell<usize>,
}

impl FetchPort for AnswersWithCommit<'_> {
    fn fetch(&self, locator: &str) -> PortResult<Fetched> {
        let mut fetched = self.fetch.fetch(locator)?;
        if locator == LOCATOR {
            self.calls.set(self.calls.get() + 1);
            fetched.metadata.revision = Some("0123456789abcdef0123456789abcdef01234567".into());
        }
        Ok(fetched)
    }
    fn list_revisions(&self, locator: &str) -> PortResult<Vec<String>> {
        self.fetch.list_revisions(locator)
    }
    fn fetch_file_at_revision(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
    ) -> PortResult<Fetched> {
        self.fetch
            .fetch_file_at_revision(repository, revision, path)
    }
}

#[test]
fn a_question_fetches_a_source_with_an_unusable_answer_once() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    integrate(&test, &world, pendulum(page));
    integrate(&test, &world, length(page));
    world.advance_days(731);
    let fetch = AnswersWithCommit {
        fetch: &world.fetch,
        calls: Cell::new(0),
    };
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };

    let answer = ask(&test, &env, &Actor::User, "Pendel", None).unwrap();
    assert_eq!(answer.claims.len(), 2);
    for view in &answer.claims {
        assert!(matches!(view.warnings[..], [Warning::Expired { .. }]));
    }
    assert_eq!(fetch.calls.get(), 1);
    ask(&test, &env, &Actor::User, "Pendel", None).unwrap();
    assert_eq!(fetch.calls.get(), 2, "the next question tries again");
}

/// A claim about the pendulum with a quote of `LOCATOR` and one of `COPY`.
fn cited_twice(test: &TestDb, world: &World) -> ClaimId {
    world.permit.allow(COPY);
    world.serve(COPY, SOURCE_TEXT);
    let mut input = pendulum(seed(test));
    input.quotes.push(QuoteInput {
        source: text_source(COPY),
        text: QUOTE.to_owned(),
        language: "de".to_owned(),
    });
    integrate(test, world, input)
}

#[test]
fn a_claim_whose_second_source_fails_carries_the_warning_although_the_first_was_checked() {
    let (test, world) = (test_db(), World::new());
    cited_twice(&test, &world);
    world.advance_days(731);
    let fetch = AnswersWithCommit {
        fetch: &world.fetch,
        calls: Cell::new(0),
    };
    let env = Env {
        fetch: &fetch,
        ..world.env()
    };
    let answer = ask(&test, &env, &Actor::User, "Pendel", None).unwrap();
    assert!(
        matches!(answer.claims[0].warnings[..], [Warning::Expired { .. }]),
        "{:?}",
        answer.claims[0].warnings
    );
}

#[test]
fn a_claim_whose_second_source_is_unreachable_carries_the_warning() {
    let (test, world) = (test_db(), World::new());
    cited_twice(&test, &world);
    world.advance_days(731);
    let error = PortError::Failed {
        port: "FetchPort",
        detail: "offline".into(),
    };
    world.fetch.fail(COPY, error);
    let answer = ask(&test, &world.env(), &Actor::User, "Pendel", None).unwrap();
    assert!(
        matches!(answer.claims[0].warnings[..], [Warning::Expired { .. }]),
        "{:?}",
        answer.claims[0].warnings
    );
}

#[test]
fn a_check_of_one_source_does_not_lift_the_mark_of_a_claim_whose_other_source_is_out_of_date() {
    let (test, world) = (test_db(), World::new());
    let claim = cited_twice(&test, &world);
    world.advance_days(731);
    test.write(|tx| upkeep::run(tx, &world.env())).unwrap();
    assert!(marked_for_recheck(&test, claim));

    let quotes = quotes(&test, &world, claim);
    recheck(&test, &world, quotes[0]);
    assert!(marked_for_recheck(&test, claim));
    recheck(&test, &world, quotes[1]);
    assert!(!marked_for_recheck(&test, claim));
}

/// A host that cannot say whether the cart's source may be fetched.
struct NoAnswerForCart<'a>(&'a dyn PermitPort);

impl PermitPort for NoAnswerForCart<'_> {
    fn is_permitted(&self, locator: &str) -> PortResult<bool> {
        if locator == CART {
            return Err(PortError::Failed {
                port: "PermitPort",
                detail: "no answer".into(),
            });
        }
        self.0.is_permitted(locator)
    }
}

#[test]
fn a_claim_that_cannot_be_revalidated_is_delivered_with_the_warning_beside_the_others() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let checked = integrate(&test, &world, pendulum(page));
    let unchecked = integrate(&test, &world, cart(&world, page));
    world.advance_days(731);

    let permit = NoAnswerForCart(&world.permit);
    let env = Env {
        permit: &permit,
        ..world.env()
    };
    let answer = ask(&test, &env, &Actor::User, "Masse", None).unwrap();
    let view = |claim: ClaimId| answer.claims.iter().find(|v| v.claim.id == claim).unwrap();
    assert!(view(checked).warnings.is_empty());
    assert!(matches!(
        view(unchecked).warnings[..],
        [Warning::Expired { .. }]
    ));
}

#[test]
fn a_successful_recheck_of_the_quote_lifts_the_mark_of_a_failed_one() {
    let (test, world) = (test_db(), World::new());
    let claim = integrate(&test, &world, pendulum(seed(&test)));
    let quote = quotes(&test, &world, claim)[0];
    world.serve(LOCATOR, "Etwas anderes.");
    recheck(&test, &world, quote);
    assert!(marked_for_recheck(&test, claim));

    world.serve(LOCATOR, SOURCE_TEXT);
    recheck(&test, &world, quote);
    assert!(!marked_for_recheck(&test, claim));
}

#[test]
fn a_new_proposal_from_the_source_lifts_the_mark_when_its_fetch_verifies_the_quote() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    world.serve(LOCATOR, "Etwas anderes.");
    recheck(&test, &world, quotes(&test, &world, claim)[0]);
    assert!(marked_for_recheck(&test, claim));

    world.serve(LOCATOR, SOURCE_TEXT);
    world.advance_days(1);
    integrate(&test, &world, length(page));
    assert!(!marked_for_recheck(&test, claim));
}

#[test]
fn the_mark_stays_while_another_quote_of_the_claim_is_not_verified() {
    let (test, world) = (test_db(), World::new());
    let claim = cited_twice(&test, &world);
    let quotes = quotes(&test, &world, claim);
    assert_eq!(quotes.len(), 2);

    world.serve(LOCATOR, "Etwas anderes.");
    world.serve(COPY, "Etwas anderes.");
    quotes
        .iter()
        .for_each(|quote| recheck(&test, &world, *quote));
    world.serve(LOCATOR, SOURCE_TEXT);
    world.serve(COPY, SOURCE_TEXT);
    recheck(&test, &world, quotes[0]);
    assert!(marked_for_recheck(&test, claim));
    recheck(&test, &world, quotes[1]);
    assert!(!marked_for_recheck(&test, claim));
}
