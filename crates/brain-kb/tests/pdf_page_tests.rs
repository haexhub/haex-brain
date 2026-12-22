//! The position of a PDF quote (T063i, FR-094): the page computed from the extraction's page
//! starts, shown by `where_from` with the version's page count.

mod common;

use brain_core::actor::Actor;
use brain_core::ports::{FetchMetadata, Fetched, PdfText};
use brain_kb::read::where_from;
use brain_kb::sources::SourceRequest;
use brain_store::db::Transactions;
use brain_store::source_repo::SourceType;
use common::*;

const PDF: &str = "notes/pendel.pdf";
const BYTES: &[u8] = b"%PDF-1.7 pendel";
const FIRST_PAGE: &str = "Vorwort.\n\n";

#[test]
fn a_pdf_quote_records_the_page_that_holds_it() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    world.permit.allow(PDF);
    world.fetch.respond(
        PDF,
        Fetched {
            bytes: BYTES.to_vec(),
            metadata: FetchMetadata {
                retrieved_from: PDF.to_owned(),
                content_type: None,
                revision: None,
            },
        },
    );
    world.pdf.respond(
        BYTES,
        PdfText {
            text: format!("{FIRST_PAGE}{PARAGRAPH}\n\nNachwort."),
            extractor_version: "pdf/1".to_owned(),
            page_starts: Some(vec![0, FIRST_PAGE.len()]),
        },
    );
    let mut input = pendulum(page);
    input.quotes[0].source = SourceRequest {
        locator: PDF.to_owned(),
        ty: SourceType::Pdf,
        file: None,
    };
    let claim = integrate(&test, &world, input);
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let origin = view.origins().next().unwrap();
    assert_eq!(origin.quote.page, Some(2));
    assert_eq!(origin.version.page_count, Some(2));
    assert_eq!(origin.quote.excerpt.text, PARAGRAPH);
}
