use brain_core::credibility::{Level, RatedBy, Rules};
use brain_core::ports::Timestamp;
use brain_core::settings::Settings;

use super::*;
use crate::permit::SettingsPermit;

#[test]
fn every_suggestion_is_a_pattern_of_a_rated_kind_with_a_proof_for_its_license() {
    let rules = Rules::builtin().unwrap();
    let catalog = Catalog::builtin();
    assert!(!catalog.topics.is_empty());
    for suggestion in catalog.topics.iter().flat_map(|topic| &topic.sources) {
        AddressPattern::parse(&suggestion.address).unwrap();
        let rating = rules.rate_publisher(
            Some(&suggestion.publisher_kind),
            Timestamp::from_unix_seconds(0),
        );
        assert_ne!(rating.level, Level::Unrated, "{}", suggestion.name);
        assert_ne!(rating.set_by, RatedBy::User);
        assert_eq!(
            suggestion.license.is_some(),
            suggestion.license_url.is_some(),
            "{}",
            suggestion.name
        );
    }
}

#[test]
fn a_suggestion_permits_nothing_until_it_is_added() {
    let permit = SettingsPermit::new(&Settings::default());
    assert!(!brain_core::ports::PermitPort::is_permitted(
        &permit,
        "https://de.wikipedia.org/wiki/Rost"
    )
    .unwrap());
}

#[test]
fn a_locator_has_the_kind_of_the_suggestion_that_covers_it() {
    let catalog = Catalog::builtin();
    assert_eq!(
        catalog.publisher_kind("https://docs.python.org/3/library/os.html"),
        Some("official_documentation")
    );
    assert_eq!(catalog.publisher_kind("https://example.org/"), None);
}
