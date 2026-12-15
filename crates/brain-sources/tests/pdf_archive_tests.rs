//! PDFs at the source edge over port fakes: the extracted text and its page count, the full
//! copy only on request, refusal without usable text (T029, T063f, FR-052, FR-096).

mod common;

use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_core::ports::{BlobPort, PdfText, PdfTextPort, PortResult, Timestamp};
use brain_sources::archive::{Archived, SourcesError};
use brain_sources::pdf_port::archive_pdf;
use common::{fetched, kept, new_version, source, World};

const PAPER: &str = "https://example.org/papers/schwarzschild.pdf";

fn pdf_text(text: &str, page_starts: Option<Vec<usize>>) -> PdfText {
    PdfText {
        text: text.to_owned(),
        extractor_version: "pdf-extract 0.12 (vault)".to_owned(),
        page_starts,
    }
}

#[test]
fn a_pdf_yields_its_extracted_text_and_records_its_page_count() {
    let world = World::new();
    world.permit.allow(PAPER);
    let original = b"%PDF-1.5 binary original";
    world
        .fetch
        .respond(PAPER, fetched(PAPER, original, Some("application/pdf")));
    let text = "Über das Gravitationsfeld. Eines Massenpunktes.";
    world
        .pdf
        .respond(original, pdf_text(text, Some(vec![0, 27])));
    let fetch = archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &[])).unwrap();
    let version = new_version(&fetch);
    assert_eq!(version.archive_hash, BlobId::of(original));
    assert_eq!(version.page_count, Some(2));
    assert_eq!(version.content_type.as_deref(), Some("application/pdf"));
    assert_eq!(fetch.extraction.text.original(), text);
    assert_eq!(fetch.extraction.page_starts, Some(vec![0, 27]));
    assert_eq!(
        fetch.extraction.fingerprint.extractor_version(),
        "pdf-extract 0.12 (vault)"
    );
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn a_pdf_without_reported_pages_has_no_page_count() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF plain", None));
    world.pdf.respond(b"%PDF plain", pdf_text("Words", None));
    let fetch = archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &[])).unwrap();
    let version = new_version(&fetch);
    assert_eq!(version.page_count, None);
    assert_eq!(version.content_type.as_deref(), Some("application/pdf"));
}

#[test]
fn a_full_copy_of_a_pdf_stores_the_original_and_its_text_once() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF kept", None));
    world
        .pdf
        .respond(b"%PDF kept", pdf_text("Kept words", None));
    let fetch = archive_pdf(&world.archiver(), &world.pdf, &kept(PAPER, &[])).unwrap();
    let copy = fetch.full_copy.unwrap();
    assert_eq!(world.blobs.get(&copy.original.hash).unwrap(), b"%PDF kept");
    assert_eq!(
        world.blobs.get(&copy.text.unwrap().hash).unwrap(),
        b"Kept words"
    );
    assert_eq!(world.blobs.writes(), 2);
}

#[test]
fn page_boundaries_that_do_not_fit_the_text_are_a_port_error() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF bad", None));
    world
        .pdf
        .respond(b"%PDF bad", pdf_text("Words", Some(vec![0, 99])));
    let error = archive_pdf(&world.archiver(), &world.pdf, &kept(PAPER, &[])).unwrap_err();
    assert!(
        matches!(
            error,
            SourcesError::Port(PortError::Failed {
                port: "PdfTextPort",
                ..
            })
        ),
        "{error:?}"
    );
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn a_pdf_without_usable_text_is_refused_with_the_reason_and_nothing_is_stored() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF scan", None));
    world
        .pdf
        .respond(b"%PDF scan", pdf_text(" \n\u{c}\t -- . ", None));
    let error = archive_pdf(&world.archiver(), &world.pdf, &kept(PAPER, &[])).unwrap_err();
    assert_eq!(
        error,
        SourcesError::NoUsableText {
            locator: PAPER.into()
        }
    );
    assert!(error.to_string().contains("no usable text"));
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn a_pdf_the_extractor_cannot_read_is_refused_and_nothing_is_stored() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"not a pdf", None));
    let error = archive_pdf(&world.archiver(), &world.pdf, &kept(PAPER, &[])).unwrap_err();
    assert!(
        matches!(
            error,
            SourcesError::Port(PortError::Failed {
                port: "PdfTextPort",
                ..
            })
        ),
        "{error:?}"
    );
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn an_identical_pdf_refetch_is_the_same_version_and_yields_its_text_again() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF same", None));
    world
        .pdf
        .respond(b"%PDF same", pdf_text("Some words", None));
    let first = archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &[])).unwrap();
    let known = [first.version.id()];
    let again = archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &known)).unwrap();
    assert_eq!(again.version, Archived::Unchanged(first.version.id()));
    assert_eq!(again.extraction, first.extraction);
}

/// Extracts like the fake but lets time pass, as a slow extractor would.
struct SlowPdf<'a> {
    world: &'a World,
}

impl PdfTextPort for SlowPdf<'_> {
    fn extract(&self, bytes: &[u8]) -> PortResult<PdfText> {
        self.world.clock.advance_seconds(120);
        self.world.pdf.extract(bytes)
    }
}

#[test]
fn the_retrieval_time_is_when_the_bytes_were_fetched_not_when_they_were_read() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF slow", None));
    world.pdf.respond(b"%PDF slow", pdf_text("Words", None));
    let fetch = archive_pdf(
        &world.archiver(),
        &SlowPdf { world: &world },
        &source(PAPER, &[]),
    )
    .unwrap();
    assert_eq!(
        new_version(&fetch).retrieved_at,
        Timestamp::from_unix_seconds(1_750_000_000)
    );
}
