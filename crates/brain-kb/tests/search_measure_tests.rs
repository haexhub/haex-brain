//! T136. Run explicitly with --ignored --nocapture. Timing is diagnostic, never a CI gate.

mod common;
use common::store;

use std::time::Instant;

use brain_core::actor::Actor;
use brain_kb::read::{search, Query};
use brain_store::{db::Transactions, fts};
use store::fixtures::{add_free_text_claim, seeded};
use store::replicas::{replica, sync};

#[test]
#[ignore = "measurement over 20,000 claims and a two-device sync"]
fn search_and_sync_a_large_wiki() {
    let (a, version) = seeded();
    let b = replica("search-peer");
    let world = common::World::new();
    let env = world.env();
    // Distinct texts with predictable posting list sizes. Reuse one source so the
    // cost of fetching documents does not enter the read measurement.
    for n in 0..20_000 {
        let text = format!(
            "Pendel im Versuch{n} aus Gruppe{} und Serie{} im Labor{}.",
            n % 1000,
            n % 100,
            n % 10
        );
        add_free_text_claim(&a, version, 100_000 + n, &text);
        if n == 999 {
            let start = Instant::now();
            sync(&a, &b);
            println!("1,000 claims, local scan and apply: {:?}", start.elapsed());
            assert_eq!(
                b.write(|tx| fts::rebuild(tx, store::OTHER_DEVICE)).unwrap(),
                1000
            );
            let peer = world.env_on(store::OTHER_DEVICE);
            let results = b
                .read(|db| {
                    search(
                        db,
                        &peer,
                        &Actor::User,
                        &Query::Terms("Versuch999".into()),
                        None,
                    )
                })
                .unwrap();
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].origins().count(), 1);
        }
    }
    let start = Instant::now();
    assert_eq!(
        a.write(|tx| fts::rebuild(tx, store::DEVICE)).unwrap(),
        20_000
    );
    println!("20,000 claims, local rebuild: {:?}", start.elapsed());
    for (word, expected) in [
        ("Fehlanzeige", 0),
        ("Versuch19999", 1),
        ("Gruppe17", 20),
        ("Serie42", 200),
        ("Labor7", 2000),
    ] {
        let query = Query::Terms(word.into());
        let mut times = Vec::new();
        for _ in 0..7 {
            let start = Instant::now();
            let hits = a
                .read(|db| search(db, &env, &Actor::User, &query, Some("Physik")))
                .unwrap();
            times.push(start.elapsed());
            assert_eq!(hits.len(), expected, "{word}");
            assert!(hits.iter().all(|hit| hit.origins().count() == 1));
        }
        times.sort();
        println!("{expected} hits: median {:?}, max {:?}", times[3], times[6]);
    }

    let start = Instant::now();
    sync(&a, &b);
    println!(
        "20,000 claims, full rescan and catch-up from 1,000: {:?}",
        start.elapsed()
    );
    assert_eq!(
        b.write(|tx| fts::rebuild(tx, store::OTHER_DEVICE)).unwrap(),
        20_000
    );
    let peer = world.env_on(store::OTHER_DEVICE);
    let results = b
        .read(|db| {
            search(
                db,
                &peer,
                &Actor::User,
                &Query::Terms("Versuch19999".into()),
                None,
            )
        })
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].origins().count(), 1);
}
