//! Checks of one quote made within one second are listed in the order they were recorded, which
//! comes from the hybrid logical clock haex-crdt stamps every row with (T141m). The time of a
//! check holds whole seconds, so it alone cannot tell such checks apart.

mod common;

use brain_core::intake::Content;
use brain_core::recheck::{CheckOutcome, CheckResult, RecordedCheck};
use brain_store::db::{CrdtTransaction, Transactions};
use brain_store::wiki_repo::{self, NewQuoteCheck, QuoteRef, StoredQuote};
use brain_store::StoreError;
use common::fixtures::*;
use common::{read_both, TestDb, DEVICE};

/// A database with one claim and its quote.
fn quoted() -> (TestDb, StoredQuote) {
    let (test, version) = seeded();
    let proposal = integrated(
        version,
        draft(version, 100, Content::Structured(pendulum(0.5))),
        &[],
    );
    record(&test, 1, &proposal).unwrap();
    let quote = match read_both!(test, |db| wiki_repo::quotes_of_claim(db, claim_id(100)))
        .unwrap()
        .remove(0)
    {
        QuoteRef::Present(quote) => *quote,
        other => panic!("{other:?}"),
    };
    (test, quote)
}

/// Appends a check made in the fixed second of these tests.
fn add(
    tx: &mut CrdtTransaction<'_>,
    quote: &StoredQuote,
    n: u128,
    result: CheckResult,
) -> Result<(), StoreError> {
    let check = RecordedCheck {
        checked_at: at(5_000),
        checked_on_device: DEVICE.to_owned(),
        result,
    };
    wiki_repo::add_quote_check(
        tx,
        &NewQuoteCheck {
            id: uuid(n),
            quote: quote.id,
            check: &check,
            verifier_version: "quote-verify/1",
        },
    )
}

fn verified(quote: &StoredQuote) -> CheckResult {
    CheckResult::Verified {
        extraction: quote.source_extraction,
    }
}

#[test]
fn checks_of_one_second_are_listed_in_the_order_they_were_recorded() {
    let (test, quote) = quoted();
    // The id of the later check sorts first, so only the order of recording lists it last.
    test.write(|tx| add(tx, &quote, 9, CheckResult::Unreachable))
        .unwrap();
    test.write(|tx| add(tx, &quote, 1, verified(&quote)))
        .unwrap();

    let checks = read_both!(test, |db| wiki_repo::quote_checks(db, quote.id)).unwrap();
    assert_eq!(
        checks.iter().map(|c| c.outcome).collect::<Vec<_>>(),
        [CheckOutcome::Unreachable, CheckOutcome::Verified]
    );
    assert_eq!(checks[0].checked_at, checks[1].checked_at);
    assert!(checks[0].recorded < checks[1].recorded);
}

#[test]
fn checks_of_one_transaction_share_their_place_in_the_order() {
    let (test, quote) = quoted();
    test.write(|tx| {
        add(tx, &quote, 9, CheckResult::Unreachable)?;
        add(tx, &quote, 1, verified(&quote))
    })
    .unwrap();

    let checks = read_both!(test, |db| wiki_repo::quote_checks(db, quote.id)).unwrap();
    assert_eq!(checks[0].recorded, checks[1].recorded);
    assert_eq!(
        checks.iter().map(|c| c.id).collect::<Vec<_>>(),
        [uuid(1), uuid(9)],
        "then by id"
    );
}

/// haex-crdt writes the HLC of the transaction into every INSERT it rewrites, so a check is
/// stamped before its transaction commits: an unstamped row would read back as corrupt.
#[test]
fn a_check_read_back_in_its_own_transaction_is_stamped_and_comes_last() {
    let (test, quote) = quoted();
    test.write(|tx| add(tx, &quote, 9, CheckResult::Unreachable))
        .unwrap();
    let in_write = test
        .write(|tx| {
            add(tx, &quote, 1, verified(&quote))?;
            wiki_repo::quote_checks(tx, quote.id)
        })
        .unwrap();
    assert_eq!(
        in_write.iter().map(|c| c.outcome).collect::<Vec<_>>(),
        [CheckOutcome::Unreachable, CheckOutcome::Verified]
    );
    assert!(in_write[0].recorded < in_write[1].recorded);

    let committed = read_both!(test, |db| wiki_repo::quote_checks(db, quote.id)).unwrap();
    assert_eq!(
        committed, in_write,
        "the stamp of the open write is the stamp kept"
    );
}
