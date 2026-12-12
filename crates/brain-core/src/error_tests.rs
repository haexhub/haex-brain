use super::*;

#[test]
fn each_failure_family_converts_into_the_umbrella_error() {
    let validation: BrainError = ValidationError::EmptyField("name").into();
    let quote: BrainError = QuoteError::NotFound.into();
    let intake: BrainError = IntakeError::MissingQuote.into();
    let port: BrainError = PortError::NotPermitted {
        locator: "https://example.org".into(),
    }
    .into();
    let lang: BrainError = LangError::UnknownLanguage("xx".into()).into();

    assert!(matches!(validation, BrainError::Validation(_)));
    assert!(matches!(quote, BrainError::Quote(_)));
    assert!(matches!(intake, BrainError::Intake(_)));
    assert!(matches!(port, BrainError::Port(_)));
    assert!(matches!(lang, BrainError::Lang(_)));
}

#[test]
fn messages_name_the_cause() {
    assert_eq!(
        ValidationError::EmptyField("name").to_string(),
        "name must not be empty"
    );
    assert_eq!(
        QuoteError::NotFound.to_string(),
        "quote not found in the source text"
    );
    assert_eq!(
        IntakeError::InvalidTransition {
            from: "proposed",
            to: "integrated"
        }
        .to_string(),
        "stage change from proposed to integrated is not allowed"
    );
    assert_eq!(
        PortError::NotPermitted {
            locator: "https://example.org".into()
        }
        .to_string(),
        "source not permitted: https://example.org"
    );
    assert_eq!(
        LangError::UnknownLanguage("xx".into()).to_string(),
        "unknown language: xx"
    );
}

/// A port call either yields its whole value or an error; the error path carries no value.
fn call_port(fail: bool) -> std::result::Result<u32, PortError> {
    if fail {
        Err(PortError::Failed {
            port: "FetchPort",
            detail: "timeout".into(),
        })
    } else {
        Ok(7)
    }
}

fn build_claim(fail: bool) -> Result<u32> {
    let value = call_port(fail)?;
    Ok(value)
}

#[test]
fn a_failed_port_call_yields_an_error_and_no_value() {
    assert_eq!(build_claim(false).unwrap(), 7);
    assert!(matches!(
        build_claim(true),
        Err(BrainError::Port(PortError::Failed {
            port: "FetchPort",
            ..
        }))
    ));
}
