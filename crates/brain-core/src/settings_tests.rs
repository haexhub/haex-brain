use super::*;

#[test]
fn defaults_match_the_spec() {
    let settings = Settings::default();
    assert!(settings.permitted_sources.is_empty());
    assert_eq!(settings.max_revision_attempts, 3);
    assert_eq!(settings.archive_report_max_age_days, 30);
    assert!(settings.freshness.is_empty());
    settings.validate().unwrap();
}

#[test]
fn empty_toml_gives_the_defaults() {
    let settings: Settings = toml::from_str("").unwrap();
    assert_eq!(settings, Settings::default());
}

#[test]
fn toml_overrides_are_read() {
    let settings: Settings = toml::from_str(
        r#"
        permitted_sources = ["https://developer.mozilla.org"]
        max_revision_attempts = 5
        archive_report_max_age_days = 7

        [freshness]
        measured_value = 365
        software_behaviour = 90
        "#,
    )
    .unwrap();

    assert_eq!(
        settings.permitted_sources,
        vec!["https://developer.mozilla.org".to_string()]
    );
    assert_eq!(settings.max_revision_attempts, 5);
    assert_eq!(settings.archive_report_max_age_days, 7);
    assert_eq!(
        settings.freshness.get(&ClaimType::MeasuredValue),
        Some(&365)
    );
    settings.validate().unwrap();
}

#[test]
fn an_unknown_key_is_rejected() {
    assert!(toml::from_str::<Settings>("max_revison_attempts = 5").is_err());
}

#[test]
fn zero_limits_are_invalid() {
    let no_attempts = Settings {
        max_revision_attempts: 0,
        ..Settings::default()
    };
    assert!(no_attempts.validate().is_err());

    let no_age = Settings {
        archive_report_max_age_days: 0,
        ..Settings::default()
    };
    assert!(no_age.validate().is_err());
}

#[test]
fn freshness_override_needs_a_known_claim_type_and_positive_days() {
    let mut settings = Settings::default();
    settings.freshness.insert(ClaimType::MeasuredValue, 10);
    settings.validate().unwrap();

    let mut settings = Settings::default();
    settings.freshness.insert(ClaimType::Event, 0);
    assert!(settings.validate().is_err());
}

#[test]
fn an_unknown_claim_type_in_the_overrides_cannot_be_read() {
    let result = toml::from_str::<Settings>("[freshness]\nrumour = 10");
    assert!(result.is_err());
}

#[test]
fn every_claim_type_of_the_data_model_is_accepted() {
    for ty in ClaimType::ALL {
        let text = format!("[freshness]\n{} = 1", ty.as_str());
        let settings: Settings = toml::from_str(&text).unwrap();
        assert_eq!(settings.freshness.get(&ty), Some(&1));
        settings.validate().unwrap();
    }
}

#[test]
fn blank_permitted_source_is_invalid() {
    let mut settings = Settings::default();
    settings.permitted_sources.push("  ".into());
    assert!(settings.validate().is_err());
}
