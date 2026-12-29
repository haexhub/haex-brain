//! A source covered by the shipped catalog is rated by its kind of publisher (FR-114).

mod common;

use brain_core::credibility::Level;
use brain_kb::sources::SourceRequest;
use brain_kb::view::claim_view;
use brain_store::db::Transactions;
use brain_store::source_repo::SourceType;
use common::{pendulum, seed, test_db, World};

#[test]
fn a_source_of_the_catalog_has_the_rating_of_its_publisher_kind() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let locator = "https://docs.python.org/3/pendel.html";
    world.permit.allow(locator);
    // The fake labels it plain text, which the web adapter reads as it is.
    world.serve(locator, common::SOURCE_TEXT);
    let mut input = pendulum(page);
    input.quotes[0].source = SourceRequest {
        locator: locator.to_owned(),
        ty: SourceType::Web,
        file: None,
    };

    let claim = common::integrate(&test, &world, input);

    let view = test.read(|db| claim_view(db, &world.env(), claim)).unwrap();
    let origin = view.origins().next().unwrap();
    assert_eq!(origin.rating.level, Level::High);
    assert_eq!(view.credibility.level, Level::High);
}
