//! Re-checks of one quote made within one second: the one recorded last is shown, whatever its
//! kind (T141m). The clock of these tests stands still, so every check falls in one second.

mod common;

use brain_core::actor::Actor;
use brain_core::ids::{ClaimId, QuoteId};
use brain_core::recheck::{RecheckDecision, RecheckReason, RecheckState, VerifiedBy};
use brain_kb::read::where_from;
use brain_kb::recheck::{recheck_quote, Revalidation};
use brain_kb::view::QuoteOrigin;
use brain_store::db::Transactions;
use common::*;

const CHANGED: &str = "Vorwort.\n\nEin mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.\n\nAnhang.";

fn claim_and_quote(test: &TestDb, world: &World) -> (ClaimId, QuoteId) {
    let claim = integrate(test, world, pendulum(seed(test)));
    world.advance_days(1);
    (claim, origin(test, world, claim).quote.id)
}

fn origin(test: &TestDb, world: &World, claim: ClaimId) -> QuoteOrigin {
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    only_origin(&view).clone()
}

/// Re-checks the quote against `text` as its source serves it now.
fn recheck(test: &TestDb, world: &World, quote: QuoteId, text: &str) -> RecheckDecision {
    world.serve(LOCATOR, text);
    match recheck_quote(test, &world.env(), &Actor::User, quote).unwrap() {
        Revalidation::Checked(mut decisions) => decisions.remove(0),
        other => panic!("not checked: {other:?}"),
    }
}

#[test]
fn a_verification_after_a_source_change_in_the_same_second_shows_verified() {
    let (test, world) = (test_db(), World::new());
    let (claim, quote) = claim_and_quote(&test, &world);
    let changed = recheck(&test, &world, quote, CHANGED);
    assert!(matches!(changed, RecheckDecision::SourceChanged { .. }));
    let verified = recheck(&test, &world, quote, SOURCE_TEXT);
    assert!(matches!(verified, RecheckDecision::Verified { .. }));

    let shown = origin(&test, &world, claim).recheck;
    assert!(
        matches!(
            &shown,
            RecheckState::Verified(last) if last.by == VerifiedBy::Refetch
                && last.at == world.clock_now()
        ),
        "{shown:?}"
    );
}

#[test]
fn a_source_change_after_a_verification_in_the_same_second_shows_to_be_rechecked() {
    let (test, world) = (test_db(), World::new());
    let (claim, quote) = claim_and_quote(&test, &world);
    recheck(&test, &world, quote, SOURCE_TEXT);
    recheck(&test, &world, quote, CHANGED);

    let shown = origin(&test, &world, claim).recheck;
    assert!(
        matches!(
            &shown,
            RecheckState::ToBeRechecked {
                reason: RecheckReason::SourceChanged { .. },
                last_success,
                ..
            } if last_success.by == VerifiedBy::Refetch
        ),
        "{shown:?}"
    );
}
