//! Shared builders and runners for the validator tests.

use std::sync::OnceLock;

use super::*;
use crate::claim::{Atom, ClaimType, Measure, StructuredValue, Value};
use crate::lang::Vocabulary;

pub fn vocabulary() -> &'static Vocabulary {
    static VOCABULARY: OnceLock<Vocabulary> = OnceLock::new();
    VOCABULARY.get_or_init(|| Vocabulary::builtin().expect("builtin vocabulary"))
}

pub fn run(
    ty: ClaimType,
    claim: &StructuredValue,
    quote: &str,
    language: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    validate(vocabulary(), ty, claim, quote, language)
}

pub fn failures(
    ty: ClaimType,
    claim: &StructuredValue,
    quote: &str,
    language: &str,
) -> Vec<ValidationFailure> {
    run(ty, claim, quote, language).expect_err("the claim should be rejected")
}

pub fn accepted(ty: ClaimType, claim: &StructuredValue, quote: &str, language: &str) -> Validated {
    run(ty, claim, quote, language).unwrap_or_else(|f| panic!("should pass, got {f:?}"))
}

pub fn term(id: &str) -> Atom {
    Atom::Term(id.into())
}

pub fn surface(text: &str) -> Atom {
    Atom::Surface(text.into())
}

pub fn measure(value: f64, unit: &str) -> Measure {
    Measure {
        value,
        unit: unit.into(),
        uncertainty: None,
    }
}

pub fn measured(subject: Atom, property: Option<Atom>, value: Measure) -> StructuredValue {
    StructuredValue::new(subject, property, Value::Measure(value))
}

pub fn text_claim(subject: Atom, property: Option<Atom>, text: &str) -> StructuredValue {
    StructuredValue::new(subject, property, Value::Text(text.into()))
}
