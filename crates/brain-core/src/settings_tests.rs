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
    assert_eq!(settings.freshness.get("measured_value"), Some(&365));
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
    settings.freshness.insert("measured_value".into(), 10);
    settings.validate().unwrap();

    settings.freshness.insert("rumour".into(), 10);
    assert!(settings.validate().is_err());

    let mut settings = Settings::default();
    settings.freshness.insert("event".into(), 0);
    assert!(settings.validate().is_err());
}

#[test]
fn every_claim_type_of_the_data_model_is_accepted() {
    for name in [
        "definition",
        "formula",
        "measured_value",
        "event",
        "software_behaviour",
        "procedure",
        "assessment",
        "opinion",
    ] {
        let mut settings = Settings::default();
        settings.freshness.insert(name.into(), 1);
        settings
            .validate()
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn blank_permitted_source_is_invalid() {
    let mut settings = Settings::default();
    settings.permitted_sources.push("  ".into());
    assert!(settings.validate().is_err());
}
