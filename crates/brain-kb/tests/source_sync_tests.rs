//! A project document, two vault databases, and a source that changes while one is offline.

mod common;
use common::store;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimType, StructuredValue, Value};
use brain_core::error::PortError;
use brain_core::intake::Content;
use brain_core::recheck::RecheckDecision;
use brain_kb::pages::add_page;
use brain_kb::propose::propose;
use brain_kb::read::{ask, where_from};
use brain_kb::recheck::{recheck_quote, Revalidation};
use brain_store::db::Transactions;
use brain_store::fts;
use brain_store::wiki_repo::PageKind;
use common::{new_claim, only_origin, pendulum, text_source, World};
use store::replicas::{replica, sync};

#[test]
fn offline_peer_keeps_the_cited_project_text_after_the_source_changes() {
    let a = replica("author");
    let b = replica("reader");
    let world = World::new();
    let original = include_str!("../../../data/credibility/rules.toml");
    let quote = "A reference work is edited, but it summarises other sources.";
    let path = "data/credibility/rules.toml";
    world.permit.allow(path);
    world.serve(path, original);
    let env = world.env();
    let peer = world.env_on(store::OTHER_DEVICE);
    let page = a
        .write(|tx| {
            add_page(
                tx,
                &Actor::User,
                "Library",
                "Reference works",
                PageKind::Concept,
            )
        })
        .unwrap();
    let mut input = pendulum(page.id);
    input.ty = ClaimType::Definition;
    input.content = Content::Structured(StructuredValue::new(
        Atom::Surface("reference work".into()),
        None,
        Value::Text("edited".into()),
    ));
    input.quotes[0].source = text_source(path);
    input.quotes[0].language = "en".into();
    input.quotes[0].text = quote.into();
    let outcome = propose(&a, &env, &Actor::User, input).unwrap();
    let id = new_claim(&outcome);
    let initial = a.read(|db| where_from(db, &env, &Actor::User, id)).unwrap();
    let origin = only_origin(&initial);
    sync(&a, &b);
    assert_eq!(
        b.write(|tx| fts::rebuild(tx, store::OTHER_DEVICE)).unwrap(),
        1
    );

    world.advance_days(1);
    world.serve(
        path,
        &original.replace(quote, "A reference work summarises other sources."),
    );
    let result = recheck_quote(&a, &env, &Actor::User, origin.quote.id).unwrap();
    let Revalidation::Checked(checks) = result else {
        panic!("source was permitted");
    };
    assert!(matches!(
        checks.as_slice(),
        [RecheckDecision::SourceChanged { .. }]
    ));
    world.fetch.fail(
        path,
        PortError::NotFound {
            port: "FetchPort",
            what: path.into(),
        },
    );
    let read = || ask(&b, &peer, &Actor::User, "reference work", Some("Library")).unwrap();
    let offline = read();
    assert_eq!(offline.claims.len(), 1);
    assert!(!offline.claims[0].claim.recheck);

    world.advance_days(1);
    sync(&a, &b);
    let updated = read();
    assert_eq!(updated.claims.len(), 1);
    let claim = &updated.claims[0];
    assert!(claim.claim.recheck);
    let cited = only_origin(claim);
    assert_eq!(cited.version.id, origin.version.id);
    assert_eq!(cited.quote.text, quote);
    assert_eq!(cited.quote.excerpt, origin.quote.excerpt);
}
