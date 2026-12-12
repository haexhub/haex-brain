use std::path::PathBuf;

use brain_core::claim::ClaimType;

use super::*;

#[test]
fn an_empty_file_gives_the_defaults() {
    let config = Config::parse("").unwrap();
    assert_eq!(config.data_dir, None);
    assert_eq!(config.model, None);
    assert_eq!(config.settings, Settings::default());
}

#[test]
fn every_section_is_read() {
    let config = Config::parse(
        r#"
        data_dir = "wiki-data"

        [model]
        endpoint = "http://127.0.0.1:8080/v1"

        [settings]
        permitted_sources = ["https://developer.mozilla.org"]
        max_revision_attempts = 2
        archive_report_max_age_days = 14

        [settings.freshness]
        measured_value = 180
        "#,
    )
    .unwrap();

    assert_eq!(config.data_dir, Some(PathBuf::from("wiki-data")));
    assert_eq!(config.model.unwrap().endpoint, "http://127.0.0.1:8080/v1");
    assert_eq!(
        config.settings.permitted_sources,
        vec!["https://developer.mozilla.org"]
    );
    assert_eq!(config.settings.max_revision_attempts, 2);
    assert_eq!(config.settings.archive_report_max_age_days, 14);
    assert_eq!(
        config.settings.freshness.get(&ClaimType::MeasuredValue),
        Some(&180)
    );
}

#[test]
fn an_unknown_key_is_an_error_at_every_level() {
    for text in [
        "datadir = \"x\"",
        "[model]\nendpoint = \"http://localhost\"\ntemperature = 0.2",
        "[settings]\nmax_revison_attempts = 2",
        "[settings.freshness]\nmeasured_value = 1\n[unknown]\na = 1",
    ] {
        let error = Config::parse(text).unwrap_err();
        assert!(matches!(error, ConfigError::Parse(_)), "{text}: {error:?}");
    }
}

#[test]
fn the_parse_error_names_the_offending_key() {
    let message = Config::parse("datadir = \"x\"").unwrap_err().to_string();
    assert!(message.contains("datadir"), "{message}");
}

#[test]
fn invalid_settings_are_rejected() {
    let error = Config::parse("[settings]\nmax_revision_attempts = 0").unwrap_err();
    assert!(matches!(error, ConfigError::Invalid(_)), "{error:?}");
    let error = Config::parse("[settings.freshness]\nmeasured_value = 0").unwrap_err();
    assert!(matches!(error, ConfigError::Invalid(_)), "{error:?}");
    let error = Config::parse("[settings.freshness]\nrumour = 3").unwrap_err();
    assert!(matches!(error, ConfigError::Parse(_)), "{error:?}");
}

#[test]
fn the_model_endpoint_must_be_an_http_url() {
    for endpoint in ["", "   ", "localhost:8080", "ftp://host/v1", "https://"] {
        let text = format!("[model]\nendpoint = \"{endpoint}\"");
        assert!(
            matches!(Config::parse(&text), Err(ConfigError::Invalid(_))),
            "{endpoint:?}"
        );
    }
    assert!(Config::parse("[model]\nendpoint = \"https://models.example.org/v1\"").is_ok());
}

#[test]
fn load_reads_a_file_and_reports_a_missing_one() {
    let dir = std::env::temp_dir().join(format!("brain-cli-config-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("brain.toml");
    std::fs::write(&file, "[settings]\nmax_revision_attempts = 4\n").unwrap();

    assert_eq!(
        Config::load(&file).unwrap().settings.max_revision_attempts,
        4
    );
    assert!(matches!(
        Config::load(&dir.join("absent.toml")),
        Err(ConfigError::Read { .. })
    ));

    std::fs::remove_dir_all(&dir).unwrap();
}
