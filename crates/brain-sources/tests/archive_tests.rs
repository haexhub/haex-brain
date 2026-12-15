//! The source edge end to end over port fakes: text file, web page and repository file are
//! fetched and fingerprinted, their text returned in memory; nothing is stored without a
//! full-copy request; a changed re-fetch yields a new version; a source that is not permitted
//! fails before any port call (T029, T063f, FR-006, FR-007, FR-028, FR-051, FR-053, FR-096,
//! FR-099, SC-039). PDFs are in `pdf_archive_tests.rs`.

mod common;

use brain_core::error::PortError;
use brain_core::ids::{BlobId, RepositoryPath, SourceVersionId};
use brain_core::ports::{BlobPort, Fetched, PdfText, PdfTextPort, PortResult, Timestamp};
use brain_sources::archive::{Archived, SourcesError};
use brain_sources::git::archive_repository_file;
use brain_sources::html::HTML_EXTRACTOR_VERSION;
use brain_sources::pdf_port::archive_pdf;
use brain_sources::web::{archive_text_file, archive_web_page, PLAIN_TEXT_EXTRACTOR_VERSION};
use common::{fetched, kept, new_version, source, World, DEVICE};

const PAGE: &str = "https://example.org/wiki/Black_hole";
const NOTES: &str = "notes/black-hole.txt";
const REPO: &str = "https://example.org/physics/simulation.git";
const PAPER: &str = "https://example.org/papers/schwarzschild.pdf";
const COMMIT: &str = "3f2a9c1e5b7d4a6f8e0c2b4d6f8a0c2e4b6d8f0a";
const HTML: &[u8] = b"<html><body><h1>Black hole</h1><p>A <b>black hole</b> is a region of spacetime.</p></body></html>";

fn lib_js() -> RepositoryPath {
    RepositoryPath::parse("src/lib.js").unwrap()
}

fn file_at(revision: &str, bytes: &[u8]) -> Fetched {
    let mut file = fetched(REPO, bytes, None);
    file.metadata.revision = Some(revision.to_owned());
    file
}

#[test]
fn a_web_page_yields_its_html_text_and_its_fingerprint_and_stores_nothing() {
    let world = World::new();
    world.permit.allow(PAGE);
    world
        .fetch
        .respond(PAGE, fetched(PAGE, HTML, Some("text/html; charset=utf-8")));
    let fetch = archive_web_page(&world.archiver(), &source(PAGE, &[])).unwrap();
    let version = new_version(&fetch);
    assert_eq!(version.archive_hash, BlobId::of(HTML));
    assert_eq!(version.byte_size, Some(HTML.len() as u64));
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
    assert_eq!(version.revision, None);
    assert_eq!(
        fetch.extraction.text.original(),
        "Black hole\n\nA black hole is a region of spacetime."
    );
    assert_eq!(
        fetch.extraction.fingerprint.extractor_version(),
        HTML_EXTRACTOR_VERSION
    );
    assert_eq!(fetch.full_copy, None);
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn a_page_served_as_plain_text_is_read_as_it_is() {
    let world = World::new();
    world.permit.allow(PAGE);
    world
        .fetch
        .respond(PAGE, fetched(PAGE, b"a < b and <p>", Some("text/plain")));
    let fetch = archive_web_page(&world.archiver(), &source(PAGE, &[])).unwrap();
    assert_eq!(fetch.extraction.text.original(), "a < b and <p>");
    assert_eq!(
        fetch.extraction.fingerprint.extractor_version(),
        PLAIN_TEXT_EXTRACTOR_VERSION
    );
}

/// A self-closing script: XML closes it on the spot, HTML reads everything after it as script.
const XHTML: &[u8] = b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>Vorher<script src=\"a.js\"/> nachher.</p></body></html>";

fn read_as(content_type: &str) -> (String, String) {
    let world = World::new();
    world.permit.allow(PAGE);
    world
        .fetch
        .respond(PAGE, fetched(PAGE, XHTML, Some(content_type)));
    let fetch = archive_web_page(&world.archiver(), &source(PAGE, &[])).unwrap();
    (
        fetch.extraction.text.original().to_owned(),
        fetch.extraction.fingerprint.extractor_version().to_owned(),
    )
}

#[test]
fn a_page_served_as_xhtml_is_read_by_the_xhtml_extractor_whatever_its_type_parameters() {
    for content_type in [
        "application/xhtml+xml",
        "Application/XHTML+XML; charset=utf-8",
    ] {
        let (text, version) = read_as(content_type);
        assert_eq!(text, "Vorher nachher.", "{content_type}");
        assert!(
            version.starts_with("xhtml-text/"),
            "{content_type}: {version}"
        );
        assert_ne!(version, HTML_EXTRACTOR_VERSION);
    }
}

#[test]
fn the_same_markup_served_as_html_is_read_by_the_html_extractor() {
    let (text, version) = read_as("text/html; charset=utf-8");
    assert_eq!(text, "Vorher");
    assert_eq!(version, HTML_EXTRACTOR_VERSION);
}

#[test]
fn a_local_text_file_is_read_as_decoded_and_recorded_as_plain_text() {
    let world = World::new();
    world.permit.allow(NOTES);
    world.fetch.respond(
        NOTES,
        fetched(NOTES, "Ein Schwarzes Loch \u{2026}".as_bytes(), None),
    );
    let fetch = archive_text_file(&world.archiver(), &source(NOTES, &[])).unwrap();
    let version = new_version(&fetch);
    assert_eq!(version.content_type.as_deref(), Some("text/plain"));
    assert_eq!(
        version.archive_hash,
        BlobId::of("Ein Schwarzes Loch \u{2026}".as_bytes())
    );
    assert_eq!(
        fetch.extraction.text.original(),
        "Ein Schwarzes Loch \u{2026}"
    );
}

#[test]
fn bytes_that_are_not_utf8_become_replacement_characters() {
    let world = World::new();
    world.permit.allow(NOTES);
    world
        .fetch
        .respond(NOTES, fetched(NOTES, b"Gr\xf6\xdfe", None));
    let fetch = archive_text_file(&world.archiver(), &source(NOTES, &[])).unwrap();
    assert_eq!(fetch.extraction.text.original(), "Gr\u{fffd}\u{fffd}e");
}

#[test]
fn a_text_file_keeps_the_content_type_its_fetch_reported_and_html_is_read_as_html() {
    let world = World::new();
    world.permit.allow(NOTES);
    world
        .fetch
        .respond(NOTES, fetched(NOTES, b"# Notes", Some("text/markdown")));
    let fetch = archive_text_file(&world.archiver(), &source(NOTES, &[])).unwrap();
    assert_eq!(
        new_version(&fetch).content_type.as_deref(),
        Some("text/markdown")
    );
    assert_eq!(fetch.extraction.text.original(), "# Notes");

    let page = "notes/page.html";
    world.permit.allow(page);
    world.fetch.respond(
        page,
        fetched(page, b"<p>Eins</p><p>Zwei</p>", Some("text/html")),
    );
    let fetch = archive_text_file(&world.archiver(), &source(page, &[])).unwrap();
    assert_eq!(fetch.extraction.text.original(), "Eins\n\nZwei");
}

#[test]
fn a_changed_refetch_yields_a_new_version_and_an_equal_one_the_same_version() {
    let world = World::new();
    world.permit.allow(PAGE);
    world.fetch.respond(PAGE, fetched(PAGE, b"<p>v1</p>", None));
    let first = archive_web_page(&world.archiver(), &source(PAGE, &[])).unwrap();

    let known = [first.version.id()];
    let again = archive_web_page(&world.archiver(), &source(PAGE, &known)).unwrap();
    assert_eq!(again.version, Archived::Unchanged(first.version.id()));
    assert_eq!(again.extraction.text.original(), "v1");

    world.clock.advance_seconds(86_400);
    world.fetch.respond(PAGE, fetched(PAGE, b"<p>v2</p>", None));
    let second = archive_web_page(&world.archiver(), &source(PAGE, &known)).unwrap();
    assert_ne!(second.version.id(), first.version.id());
    assert_eq!(
        new_version(&second).retrieved_at,
        Timestamp::from_unix_seconds(1_750_086_400)
    );
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn a_source_that_is_not_permitted_fails_before_any_port_call() {
    let world = World::new();
    world.fetch.respond(PAGE, fetched(PAGE, b"<p>x</p>", None));
    world.fetch.respond(NOTES, fetched(NOTES, b"x", None));
    world
        .fetch
        .respond_file(REPO, COMMIT, &lib_js(), file_at(COMMIT, b"x"));
    for result in [
        archive_web_page(&world.archiver(), &kept(PAGE, &[])),
        archive_text_file(&world.archiver(), &kept(NOTES, &[])),
        archive_repository_file(&world.archiver(), &kept(REPO, &[]), COMMIT, &lib_js()),
        archive_pdf(&world.archiver(), &panicking_pdf(), &kept(PAPER, &[])),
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
    assert_eq!(world.blobs.writes(), 0);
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
    let error = archive_web_page(&world.archiver(), &kept(PAGE, &[])).unwrap_err();
    assert!(matches!(
        error,
        SourcesError::Port(PortError::Failed { .. })
    ));
    assert_eq!(world.blobs.writes(), 0);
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
fn a_fetch_that_names_a_revision_is_not_read_as_a_text_file() {
    let directory = "projects/simulation";
    let world = World::new();
    world.permit.allow(directory);
    let mut answer = fetched(directory, b"files at the commit", None);
    answer.metadata.revision = Some(COMMIT.to_owned());
    world.fetch.respond(directory, answer);
    let error = archive_text_file(&world.archiver(), &kept(directory, &[])).unwrap_err();
    assert!(matches!(error, SourcesError::Invalid(_)), "{error:?}");
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn version_ids_follow_the_core_derivation() {
    let world = World::new();
    world.permit.allow(PAGE);
    world.fetch.respond(PAGE, fetched(PAGE, b"<p>id</p>", None));
    let src = source(PAGE, &[]);
    let fetch = archive_web_page(&world.archiver(), &src).unwrap();
    assert_eq!(
        fetch.version.id(),
        SourceVersionId::derive(&src.id, &BlobId::of(b"<p>id</p>"))
    );
}

#[test]
fn a_full_copy_of_a_web_page_stores_the_html_and_its_text_once() {
    let world = World::new();
    world.permit.allow(PAGE);
    world.fetch.respond(PAGE, fetched(PAGE, HTML, None));
    let fetch = archive_web_page(&world.archiver(), &kept(PAGE, &[])).unwrap();
    let copy = fetch.full_copy.expect("the full copy was requested");
    assert_eq!(world.blobs.get(&copy.original.hash).unwrap(), HTML);
    let text = copy.text.expect("the page text differs from its HTML");
    assert_eq!(
        world.blobs.get(&text.hash).unwrap(),
        fetch.extraction.text.original().as_bytes()
    );
    assert_eq!(world.blobs.writes(), 2);
    assert_eq!(world.blobs.len(), 2);
}

#[test]
fn a_large_generated_source_writes_no_blob_without_a_full_copy_request() {
    let paragraph = "Ein langer Absatz über Schwarze Löcher und ihre Masse. ".repeat(40);
    let text = format!("{paragraph}\n\n").repeat(500);
    let world = World::new();
    world.permit.allow(NOTES);
    world
        .fetch
        .respond(NOTES, fetched(NOTES, text.as_bytes(), None));
    let fetch = archive_text_file(&world.archiver(), &source(NOTES, &[])).unwrap();
    assert!(text.len() > 1_000_000);
    assert_eq!(new_version(&fetch).byte_size, Some(text.len() as u64));
    assert_eq!(fetch.full_copy, None);
    assert_eq!(world.blobs.writes(), 0);
    assert!(world.blobs.is_empty());
}

#[test]
fn a_repository_file_is_read_at_the_given_commit() {
    let world = World::new();
    world.permit.allow(REPO);
    world.fetch.respond_file(
        REPO,
        COMMIT,
        &lib_js(),
        file_at(COMMIT, b"export const c = 299792458;\n"),
    );
    let fetch =
        archive_repository_file(&world.archiver(), &kept(REPO, &[]), COMMIT, &lib_js()).unwrap();
    let version = new_version(&fetch);
    assert_eq!(version.revision.as_deref(), Some(COMMIT));
    assert_eq!(
        version.archive_hash,
        BlobId::of_repository_commit(REPO, COMMIT).unwrap()
    );
    assert_eq!(version.byte_size, None);
    assert_eq!(fetch.extraction.path, Some(lib_js()));
    assert_eq!(
        fetch.extraction.text.original(),
        "export const c = 299792458;\n"
    );
    assert_eq!(
        fetch.full_copy, None,
        "a repository version has no full copy"
    );
    assert_eq!(
        world.fetch.file_calls(),
        vec![(REPO.to_owned(), COMMIT.to_owned(), "src/lib.js".to_owned())]
    );
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn two_files_of_one_commit_are_one_version_with_two_extractions() {
    let world = World::new();
    world.permit.allow(REPO);
    let readme = RepositoryPath::parse("README.md").unwrap();
    world
        .fetch
        .respond_file(REPO, COMMIT, &lib_js(), file_at(COMMIT, b"same\n"));
    world
        .fetch
        .respond_file(REPO, COMMIT, &readme, file_at(COMMIT, b"same\n"));
    let one =
        archive_repository_file(&world.archiver(), &source(REPO, &[]), COMMIT, &lib_js()).unwrap();
    let known = [one.version.id()];
    let two =
        archive_repository_file(&world.archiver(), &source(REPO, &known), COMMIT, &readme).unwrap();
    assert_eq!(two.version, Archived::Unchanged(one.version.id()));
    assert_ne!(one.extraction.id, two.extraction.id);
}

#[test]
fn a_revision_that_is_not_an_exact_commit_is_refused_before_any_port_call() {
    for revision in [
        "main",
        "3f2a9c1",
        " ",
        "",
        "3F2A9C1E5B7D4A6F8E0C2B4D6F8A0C2E4B6D8F0A",
    ] {
        let world = World::new();
        world.permit.allow(REPO);
        let error =
            archive_repository_file(&world.archiver(), &source(REPO, &[]), revision, &lib_js())
                .unwrap_err();
        assert_eq!(
            error,
            SourcesError::NotExactRevision {
                locator: REPO.into(),
                found: Some(revision.to_owned()),
            }
        );
        assert!(world.fetch.calls().is_empty(), "{revision:?}");
    }
}

#[test]
fn a_fetch_that_answers_with_another_revision_is_refused() {
    let other = "a".repeat(40);
    for answered in [None, Some(other.as_str())] {
        let world = World::new();
        world.permit.allow(REPO);
        let mut file = fetched(REPO, b"x", None);
        file.metadata.revision = answered.map(str::to_owned);
        world.fetch.respond_file(REPO, COMMIT, &lib_js(), file);
        let error =
            archive_repository_file(&world.archiver(), &source(REPO, &[]), COMMIT, &lib_js())
                .unwrap_err();
        assert_eq!(
            error,
            SourcesError::OtherRevision {
                locator: REPO.into(),
                asked: COMMIT.into(),
                found: answered.map(str::to_owned),
            }
        );
    }
}

#[test]
fn a_sha256_repository_revision_is_exact_too() {
    let world = World::new();
    world.permit.allow(REPO);
    let sha256 = "a".repeat(64);
    world
        .fetch
        .respond_file(REPO, &sha256, &lib_js(), file_at(&sha256, b"x"));
    let fetch =
        archive_repository_file(&world.archiver(), &source(REPO, &[]), &sha256, &lib_js()).unwrap();
    assert_eq!(new_version(&fetch).revision, Some(sha256));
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
