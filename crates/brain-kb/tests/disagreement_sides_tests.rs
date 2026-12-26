//! `ask` and `search` never return one side of an open disagreement without the others (T074,
//! FR-016, contracts/knowledge-access.md).

mod common;

use brain_core::actor::Actor;
use brain_core::conflict::Finding;
use brain_core::credibility::Level;
use brain_core::ids::{ClaimId, DisagreementId, PageId};
use brain_kb::decide::dismiss;
use brain_kb::json::claim_json;
use brain_kb::propose::propose;
use brain_kb::ratings::rate_source;
use brain_kb::read::{ask, search, where_from, Query};
use brain_kb::view::ClaimView;
use brain_store::db::Transactions;
use common::*;

fn ids(views: &[ClaimView]) -> Vec<ClaimId> {
    views.iter().map(|view| view.claim.id).collect()
}

fn asked(test: &TestDb, world: &World, question: &str) -> Vec<ClaimView> {
    ask(test, &world.env(), &Actor::User, question, Some("Physik"))
        .unwrap()
        .claims
}

fn searched(test: &TestDb, world: &World, terms: &str) -> Vec<ClaimView> {
    let query = Query::Terms(terms.to_owned());
    test.read(|db| search(db, &world.env(), &Actor::User, &query, Some("Physik")))
        .unwrap()
}

/// The pendulum's mass as 0.5 kg and as 7 kg; only the second holds the word `7`.
fn disputed(test: &TestDb, world: &World) -> (PageId, ClaimId, ClaimId) {
    let page = seed(test);
    let half = integrate(test, world, pendulum(page));
    let seven = weighed(world, page, "notes/sieben.txt", "7,00", 7.0);
    (page, half, integrate(test, world, seven))
}

fn settle(test: &TestDb, world: &World, id: DisagreementId) {
    test.write(|tx| dismiss(tx, &world.env(), &Actor::User, id))
        .unwrap();
}

#[test]
fn a_hit_brings_the_claim_it_disagrees_with_until_the_user_settles_it() {
    let (test, world) = (test_db(), World::new());
    let (_, half, seven) = disputed(&test, &world);
    for found in [asked(&test, &world, "7"), searched(&test, &world, "7")] {
        assert_eq!(ids(&found), [seven, half], "the hit first");
        let named = &claim_json(&found[0])["disagreements"][0];
        assert_eq!(named["other_claim"], half.to_string());
        assert_eq!(found[0].disagreements, found[1].disagreements);
    }
    let open = asked(&test, &world, "7")[0].disagreements[0].id;
    settle(&test, &world, open);
    for found in [asked(&test, &world, "7"), searched(&test, &world, "7")] {
        assert_eq!(ids(&found), [seven]);
        assert!(found[0].disagreements.is_empty());
    }
}

#[test]
fn a_side_brings_its_own_other_sides_too() {
    let (test, world) = (test_db(), World::new());
    let (page, half, seven) = disputed(&test, &world);
    let nine = weighed(&world, page, "notes/neun.txt", "9,00", 9.0);
    let outcome = propose(&test, &world.env(), &Actor::User, nine).unwrap();
    let nine = new_claim(&outcome);
    for finding in &outcome.findings {
        match finding {
            Finding::Disagreement(found) if found.claims.contains(&half) => {
                settle(&test, &world, found.id);
            }
            _ => {}
        }
    }
    // Left are 9 against 7 and 7 against 0.5.
    let found = asked(&test, &world, "9");
    assert_eq!(found[0].claim.id, nine);
    let mut all = ids(&found);
    all.sort();
    let mut expected = vec![half, seven, nine];
    expected.sort();
    assert_eq!(all, expected);
}

#[test]
fn a_better_rated_claim_does_not_come_between_the_sides() {
    let (test, world) = (test_db(), World::new());
    let (page, half, seven) = disputed(&test, &world);
    let cart = integrate(&test, &world, cart(&world, page));
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, cart))
        .unwrap();
    let source = only_origin(&view).source.id;
    test.write(|tx| {
        let reasons = ["Lehrbuch".to_owned()];
        rate_source(
            tx,
            &world.env(),
            &Actor::User,
            source,
            Level::High,
            &reasons,
        )
    })
    .unwrap();
    // 7 kg holds two of the words, the cart and 0.5 kg hold one each.
    let found = asked(&test, &world, "Pendel 7 Wagen");
    assert_eq!(ids(&found), [seven, half, cart]);
}
