use brain_core::error::{LangError, PortError};
use brain_kb::KbError;
use brain_sources::archive::SourcesError;
use brain_store::StoreError;

use super::*;
use crate::config::Config;

fn code(error: KbError) -> u8 {
    CliError::from(error).code
}

#[test]
fn a_refused_level_or_source_is_a_permission_failure() {
    let refused = KbError::NotAllowed {
        actor: "agent",
        operation: "propose",
    };
    assert_eq!(code(refused), PORT);
    let not_permitted = SourcesError::Port(PortError::NotPermitted {
        locator: "notes/fremd.txt".into(),
    });
    assert_eq!(code(not_permitted.into()), PORT);
    assert_eq!(CliError::from(StoreError::NotOwner).code, PORT);
}

#[test]
fn a_port_or_database_failure_is_code_three() {
    let failed = PortError::Failed {
        port: "FetchPort",
        detail: "offline".into(),
    };
    assert_eq!(code(SourcesError::Port(failed).into()), PORT);
    let sql = StoreError::Sql(rusqlite::Error::InvalidQuery);
    assert_eq!(code(sql.into()), PORT);
}

#[test]
fn a_missing_record_or_invalid_input_is_a_failed_check() {
    let missing = StoreError::NotFound {
        what: "claim",
        id: "x".into(),
    };
    assert_eq!(code(missing.into()), FAILED);
    assert_eq!(code(KbError::Invalid("leer".into())), FAILED);
    assert_eq!(code(LangError::UnknownLanguage("xx".into()).into()), FAILED);
}

#[test]
fn an_unreadable_config_is_a_usage_error() {
    let error = Config::parse("unknown = 1").unwrap_err();
    assert_eq!(CliError::from(error).code, USAGE);
}
