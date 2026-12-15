//! The archiver end to end over port fakes: text file, web page, PDF and repository are
//! archived; a changed re-fetch yields a new version and keeps the old one; a source that is not
//! permitted fails before any port call (T029, FR-006, FR-007, FR-028, FR-051 to FR-053).

mod common;

use brain_core::error::PortError;
use brain_core::ids::{BlobId, SourceVersionId};
use brain_core::ports::{BlobPort, PdfText, PdfTextPort, PortResult, Timestamp};
use brain_sources::archive::{Archived, SourcesError};
use brain_sources::git::archive_repository;
use brain_sources::pdf_port::archive_pdf;
use brain_sources::web::{archive_text_file, archive_web_page};
use common::{fetched, new_version, source, World, DEVICE};

const PAGE: &str = "https://example.org/wiki/Black_hole";
const NOTES: &str = "notes/black-hole.txt";
const REPO: &str = "https://example.org/physics/simulation.git";
const PAPER: &str = "https://example.org/papers/schwarzschild.pdf";
const COMMIT: &str = "3f2a9c1e5b7d4a6f8e0c2b4d6f8a0c2e4b6d8f0a";

fn repository_snapshot(bytes: &[u8], revision: Option<&str>) -> brain_core::ports::Fetched {
    let mut snapshot = fetched(REPO, bytes, None);
    snapshot.metadata.revision = revision.map(str::to_owned);
    snapshot
}

#[test]
fn a_web_page_is_archived_as_its_html_bytes_with_retrieval_details() {
    let world = World::new();
    world.permit.allow(PAGE);
    let html = b"<html><body><p>A black hole is a region of spacetime.</p></body></html>";
    world
        .fetch
        .respond(PAGE, fetched(PAGE, html, Some("text/html; charset=utf-8")));
    let version = new_version(archive_web_page(&world.archiver(), &source(PAGE, &[])).unwrap());
    assert_eq!(
        world.blobs.get(&version.archive_hash).unwrap(),
        html.to_vec()
    );
    assert_eq!(version.retrieved_from, PAGE);
    assert_eq!(
        version.content_type.as_deref(),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        version.retrieved_at,
        Timestamp::from_unix_seconds(1_750_000_000)
    );
    assert_eq!(version.acquired_on_device, DEVICE);
    assert_eq!(version.text, None);
    assert_eq!(version.revision, None);
}

#[test]
fn a_local_text_file_is_archived_and_recorded_as_plain_text() {
    let world = World::new();
    world.permit.allow(NOTES);
    world
        .fetch
        .respond(NOTES, fetched(NOTES, b"Ein Schwarzes Loch ...", None));
    let version = new_version(archive_text_file(&world.archiver(), &source(NOTES, &[])).unwrap());
    assert_eq!(version.content_type.as_deref(), Some("text/plain"));
    assert_eq!(version.archive_hash, BlobId::of(b"Ein Schwarzes Loch ..."));
    assert_eq!(version.retrieved_from, NOTES);
}

#[test]
fn a_text_file_keeps_the_content_type_its_fetch_reported() {
    let world = World::new();
    world.permit.allow(NOTES);
    world
        .fetch
        .respond(NOTES, fetched(NOTES, b"# Notes", Some("text/markdown")));
    let version = new_version(archive_text_file(&world.archiver(), &source(NOTES, &[])).unwrap());
    assert_eq!(version.content_type.as_deref(), Some("text/markdown"));
}

#[test]
fn a_changed_refetch_yields_a_new_version_and_keeps_the_old_one() {
    let world = World::new();
    world.permit.allow(PAGE);
    world.fetch.respond(PAGE, fetched(PAGE, b"<p>v1</p>", None));
    let first = new_version(archive_web_page(&world.archiver(), &source(PAGE, &[])).unwrap());

    world.clock.advance_seconds(86_400);
    world.fetch.respond(PAGE, fetched(PAGE, b"<p>v2</p>", None));
    let known = [first.id];
    let second = new_version(archive_web_page(&world.archiver(), &source(PAGE, &known)).unwrap());

    assert_ne!(second.id, first.id);
    assert_eq!(
        second.retrieved_at,
        Timestamp::from_unix_seconds(1_750_086_400)
    );
    assert_eq!(world.blobs.get(&first.archive_hash).unwrap(), b"<p>v1</p>");
    assert_eq!(world.blobs.get(&second.archive_hash).unwrap(), b"<p>v2</p>");
}

#[test]
fn an_identical_refetch_yields_no_new_version() {
    let world = World::new();
    world.permit.allow(PAGE);
    world
        .fetch
        .respond(PAGE, fetched(PAGE, b"<p>same</p>", None));
    let first = archive_web_page(&world.archiver(), &source(PAGE, &[])).unwrap();
    let known = [first.id()];
    let again = archive_web_page(&world.archiver(), &source(PAGE, &known)).unwrap();
    assert_eq!(again, Archived::Unchanged(first.id()));
}

#[test]
fn a_source_that_is_not_permitted_fails_before_any_port_call() {
    let world = World::new();
    world.fetch.respond(PAGE, fetched(PAGE, b"<p>x</p>", None));
    world.fetch.respond(NOTES, fetched(NOTES, b"x", None));
    world
        .fetch
        .respond(REPO, repository_snapshot(b"tree", Some(COMMIT)));
    for result in [
        archive_web_page(&world.archiver(), &source(PAGE, &[])),
        archive_text_file(&world.archiver(), &source(NOTES, &[])),
        archive_repository(&world.archiver(), &source(REPO, &[])),
        archive_pdf(&world.archiver(), &panicking_pdf(), &source(PAPER, &[])),
    ] {
        assert!(
            matches!(
                result,
                Err(SourcesError::Port(PortError::NotPermitted { .. }))
            ),
            "{result:?}"
        );
    }
    assert!(world.fetch.calls().is_empty());
    assert!(world.blobs.is_empty());
}

#[test]
fn a_failed_fetch_yields_no_version_and_stores_nothing() {
    let world = World::new();
    world.permit.allow(PAGE);
    world.fetch.fail(
        PAGE,
        PortError::Failed {
            port: "FetchPort",
            detail: "HTTP 503".into(),
        },
    );
    let error = archive_web_page(&world.archiver(), &source(PAGE, &[])).unwrap_err();
    assert!(matches!(
        error,
        SourcesError::Port(PortError::Failed { .. })
    ));
    assert!(world.blobs.is_empty());
}

#[test]
fn a_page_must_be_a_web_address_and_a_text_file_must_not_be() {
    let world = World::new();
    world.permit.allow(NOTES);
    world.permit.allow(PAGE);
    let page_error = archive_web_page(&world.archiver(), &source(NOTES, &[])).unwrap_err();
    let file_error = archive_text_file(&world.archiver(), &source(PAGE, &[])).unwrap_err();
    assert!(
        matches!(page_error, SourcesError::Invalid(_)),
        "{page_error:?}"
    );
    assert!(
        matches!(file_error, SourcesError::Invalid(_)),
        "{file_error:?}"
    );
    assert!(world.fetch.calls().is_empty());
}

#[test]
fn a_repository_directory_is_not_archived_as_a_text_file() {
    let directory = "projects/simulation";
    let world = World::new();
    world.permit.allow(directory);
    let mut snapshot = fetched(directory, b"files at the commit", None);
    snapshot.metadata.revision = Some(COMMIT.to_owned());
    world.fetch.respond(directory, snapshot);
    let error = archive_text_file(&world.archiver(), &source(directory, &[])).unwrap_err();
    assert!(matches!(error, SourcesError::Invalid(_)), "{error:?}");
    assert!(world.blobs.is_empty());
}

#[test]
fn version_ids_follow_the_core_derivation() {
    let world = World::new();
    world.permit.allow(PAGE);
    world.fetch.respond(PAGE, fetched(PAGE, b"<p>id</p>", None));
    let src = source(PAGE, &[]);
    let version = new_version(archive_web_page(&world.archiver(), &src).unwrap());
    assert_eq!(
        version.id,
        SourceVersionId::derive(&src.id, &BlobId::of(b"<p>id</p>"))
    );
}

#[test]
fn a_repository_is_archived_with_its_exact_revision_as_the_version() {
    let world = World::new();
    world.permit.allow(REPO);
    world.fetch.respond(
        REPO,
        repository_snapshot(b"files at the commit", Some(COMMIT)),
    );
    let version = new_version(archive_repository(&world.archiver(), &source(REPO, &[])).unwrap());
    assert_eq!(version.revision.as_deref(), Some(COMMIT));
    assert_eq!(
        world.blobs.get(&version.archive_hash).unwrap(),
        b"files at the commit"
    );
    assert_eq!(version.retrieved_from, REPO);
}

#[test]
fn a_repository_without_an_exact_revision_is_refused_and_nothing_is_stored() {
    for revision in [
        None,
        Some("main"),
        Some("3f2a9c1"),
        Some(" "),
        Some("3F2A9C1E5B7D4A6F8E0C2B4D6F8A0C2E4B6D8F0A"),
    ] {
        let world = World::new();
        world.permit.allow(REPO);
        world
            .fetch
            .respond(REPO, repository_snapshot(b"files", revision));
        let error = archive_repository(&world.archiver(), &source(REPO, &[])).unwrap_err();
        assert_eq!(
            error,
            SourcesError::NotExactRevision {
                locator: REPO.into(),
                found: revision.map(str::to_owned),
            }
        );
        assert!(world.blobs.is_empty(), "{revision:?}");
    }
}

#[test]
fn a_sha256_repository_revision_is_exact_too() {
    let world = World::new();
    world.permit.allow(REPO);
    let sha256 = "a".repeat(64);
    world
        .fetch
        .respond(REPO, repository_snapshot(b"files", Some(&sha256)));
    let version = new_version(archive_repository(&world.archiver(), &source(REPO, &[])).unwrap());
    assert_eq!(version.revision, Some(sha256));
}

fn pdf_text(text: &str) -> PdfText {
    PdfText {
        text: text.to_owned(),
        extractor_version: "pdf-extract 0.12 (vault)".to_owned(),
        page_starts: None,
    }
}

/// A PDF port that must never be reached.
struct PanickingPdf;

impl PdfTextPort for PanickingPdf {
    fn extract(&self, _bytes: &[u8]) -> PortResult<PdfText> {
        panic!("the PDF port was called");
    }
}

fn panicking_pdf() -> PanickingPdf {
    PanickingPdf
}

#[test]
fn a_pdf_keeps_its_original_next_to_the_extracted_text() {
    let world = World::new();
    world.permit.allow(PAPER);
    let original = b"%PDF-1.5 binary original";
    world
        .fetch
        .respond(PAPER, fetched(PAPER, original, Some("application/pdf")));
    world.pdf.respond(
        original,
        pdf_text("Über das Gravitationsfeld eines Massenpunktes"),
    );
    let version =
        new_version(archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &[])).unwrap());
    assert_eq!(
        world.blobs.get(&version.archive_hash).unwrap(),
        original.to_vec()
    );
    let text = version.text.expect("extracted text is kept");
    assert_eq!(
        world.blobs.get(&text.hash).unwrap(),
        "Über das Gravitationsfeld eines Massenpunktes".as_bytes()
    );
    assert_eq!(
        version.extractor_version.as_deref(),
        Some("pdf-extract 0.12 (vault)")
    );
    assert_eq!(version.content_type.as_deref(), Some("application/pdf"));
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
        .respond(b"%PDF scan", pdf_text(" \n\u{c}\t -- . "));
    let error = archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &[])).unwrap_err();
    assert_eq!(
        error,
        SourcesError::NoUsableText {
            locator: PAPER.into()
        }
    );
    assert!(error.to_string().contains("no usable text"));
    assert!(world.blobs.is_empty());
}

#[test]
fn a_pdf_the_extractor_cannot_read_is_refused_and_nothing_is_stored() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"not a pdf", None));
    let error = archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &[])).unwrap_err();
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
    assert!(world.blobs.is_empty());
}

#[test]
fn an_identical_pdf_refetch_is_no_new_version_and_skips_extraction() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF same", None));
    world.pdf.respond(b"%PDF same", pdf_text("Some words"));
    let first = archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &[])).unwrap();
    let known = [first.id()];
    let again = archive_pdf(&world.archiver(), &panicking_pdf(), &source(PAPER, &known)).unwrap();
    assert_eq!(again, Archived::Unchanged(first.id()));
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
fn the_retrieval_time_is_when_the_bytes_were_fetched_not_when_they_were_stored() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF slow", None));
    world.pdf.respond(b"%PDF slow", pdf_text("Words"));
    let version = new_version(
        archive_pdf(
            &world.archiver(),
            &SlowPdf { world: &world },
            &source(PAPER, &[]),
        )
        .unwrap(),
    );
    assert_eq!(
        version.retrieved_at,
        Timestamp::from_unix_seconds(1_750_000_000)
    );
}

#[test]
fn a_pdf_without_a_reported_content_type_is_recorded_as_a_pdf() {
    let world = World::new();
    world.permit.allow(PAPER);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, b"%PDF plain", None));
    world.pdf.respond(b"%PDF plain", pdf_text("Words"));
    let version =
        new_version(archive_pdf(&world.archiver(), &world.pdf, &source(PAPER, &[])).unwrap());
    assert_eq!(version.content_type.as_deref(), Some("application/pdf"));
}
