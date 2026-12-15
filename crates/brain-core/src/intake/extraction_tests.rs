//! A quote names the extraction it was taken from; intake checks it against that extraction's
//! text only and derives the quote id from it (data-model `Quote`).

use uuid::Uuid;

use crate::error::IntakeError;
use crate::ids::{QuoteId, SourceExtractionId};
use crate::intake::test_helpers_tests::*;
use crate::intake::*;

fn extraction(n: u128) -> SourceExtractionId {
    SourceExtractionId::from_uuid(Uuid::from_u128(n))
}

fn in_extraction(n: u128) -> SourceMaterial<'static> {
    SourceMaterial {
        extraction: Some(extraction(n)),
        ..source(1, SourceOrigin::External)
    }
}

#[test]
fn a_quote_naming_an_extraction_outside_the_material_is_an_unknown_source() {
    let mut d = good();
    d.quotes[0].source_extraction = Some(extraction(2));
    let sources = [in_extraction(1)];
    let proposal = intake(&context(&sources, &[]), d);
    assert_eq!(intake_reason(&proposal), &IntakeError::UnknownSourceVersion);
}

#[test]
fn a_quote_in_its_extraction_gets_the_id_of_that_extraction_and_span() {
    let mut d = good();
    d.quotes[0].source_extraction = Some(extraction(1));
    let sources = [in_extraction(1)];
    let proposal = intake(&context(&sources, &[]), d);
    assert_eq!(proposal.stage(), Stage::Checked, "{:?}", proposal.checks());
    let accepted = &proposal.checked().unwrap().quotes[0];
    assert_eq!(accepted.source_extraction, Some(extraction(1)));
    assert_eq!(
        accepted.id,
        QuoteId::derive_in_extraction(&extraction(1), &accepted.verified.normalized_span())
    );
}
