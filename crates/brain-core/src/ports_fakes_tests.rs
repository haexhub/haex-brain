use super::*;
use crate::actor::{AccessLevel, Actor};
use crate::error::PortError;
use crate::ids::{BlobId, RepositoryPath};
use crate::ports::{
    ActorPort, BlobPort, ClockPort, FetchMetadata, FetchPort, Fetched, PdfText, PdfTextPort,
    PermitPort, Timestamp,
};

fn page(body: &str) -> Fetched {
    Fetched {
        bytes: body.as_bytes().to_vec(),
        metadata: FetchMetadata {
            retrieved_from: "https://example.org/page".into(),
            content_type: Some("text/html".into()),
            revision: None,
        },
    }
}

#[test]
fn fixed_clock_stands_still_until_advanced() {
    let clock = FixedClock::new(Timestamp::from_unix_seconds(1_000));
    assert_eq!(clock.now(), Timestamp::from_unix_seconds(1_000));
    assert_eq!(clock.now(), Timestamp::from_unix_seconds(1_000));
    clock.advance_seconds(86_400);
    assert_eq!(clock.now(), Timestamp::from_unix_seconds(87_400));
}

#[test]
fn timestamp_counts_whole_days_between_two_instants() {
    let earlier = Timestamp::from_unix_seconds(0);
    let later = Timestamp::from_unix_seconds(2 * 86_400 + 5);
    assert_eq!(later.days_since(earlier), 2);
    assert_eq!(earlier.days_since(later), -3);
}

#[test]
fn blobs_are_content_addressed() {
    let blobs = MemoryBlobs::new();
    let id = blobs.put(b"hello").unwrap();
    assert_eq!(id, BlobId::of(b"hello"));
    assert!(blobs.exists(&id).unwrap());
    assert_eq!(blobs.get(&id).unwrap(), b"hello");

    // The same bytes land on the same blob.
    assert_eq!(blobs.put(b"hello").unwrap(), id);
    assert_eq!(blobs.len(), 1);
}

#[test]
fn deleting_a_blob_removes_it_and_a_missing_blob_is_an_error() {
    let blobs = MemoryBlobs::new();
    let id = blobs.put(b"x").unwrap();
    blobs.delete(&id).unwrap();
    assert!(!blobs.exists(&id).unwrap());
    assert!(matches!(
        blobs.get(&id),
        Err(PortError::NotFound {
            port: "BlobPort",
            ..
        })
    ));
    assert!(matches!(blobs.delete(&id), Err(PortError::NotFound { .. })));
}

#[test]
fn scripted_fetch_answers_only_what_it_was_told() {
    let fetch = ScriptedFetch::new();
    fetch.respond("https://example.org/page", page("<p>one</p>"));
    let got = fetch.fetch("https://example.org/page").unwrap();
    assert_eq!(got.bytes, b"<p>one</p>");
    assert_eq!(got.metadata.content_type.as_deref(), Some("text/html"));
    assert!(matches!(
        fetch.fetch("https://example.org/other"),
        Err(PortError::NotFound {
            port: "FetchPort",
            ..
        })
    ));
}

#[test]
fn scripted_fetch_can_change_its_answer_and_fail_on_demand() {
    let fetch = ScriptedFetch::new();
    fetch.respond("a", page("v1"));
    assert_eq!(fetch.fetch("a").unwrap().bytes, b"v1");
    fetch.respond("a", page("v2"));
    assert_eq!(fetch.fetch("a").unwrap().bytes, b"v2");

    fetch.fail(
        "a",
        PortError::Failed {
            port: "FetchPort",
            detail: "timeout".into(),
        },
    );
    assert!(matches!(fetch.fetch("a"), Err(PortError::Failed { .. })));
}

#[test]
fn scripted_fetch_records_every_call_and_lists_revisions() {
    let fetch = ScriptedFetch::new();
    assert!(fetch.calls().is_empty());
    fetch.respond("a", page("x"));
    fetch.set_revisions("repo", vec!["abc123".into(), "def456".into()]);

    let _ = fetch.fetch("a");
    let _ = fetch.fetch("missing");
    assert_eq!(
        fetch.list_revisions("repo").unwrap(),
        vec!["abc123", "def456"]
    );
    assert_eq!(fetch.calls(), vec!["a", "missing", "repo"]);
}

#[test]
fn fake_pdf_text_returns_scripted_text_with_extractor_version() {
    let pdf = FakePdfText::new();
    pdf.respond(
        b"%PDF-fixture",
        PdfText {
            text: "Extracted text".into(),
            extractor_version: "fake-1".into(),
            page_starts: Some(vec![0]),
        },
    );
    let got = pdf.extract(b"%PDF-fixture").unwrap();
    assert_eq!(got.text, "Extracted text");
    assert_eq!(got.extractor_version, "fake-1");
    assert_eq!(got.page_count(), Some(1));
    assert!(matches!(
        pdf.extract(b"other"),
        Err(PortError::Failed {
            port: "PdfTextPort",
            ..
        })
    ));
}

#[test]
fn fake_permit_allows_nothing_by_default_and_ignores_spelling_variants() {
    let permit = FakePermit::new();
    assert!(!permit.is_permitted("https://example.org/doc").unwrap());
    permit.allow("https://Example.org/doc/");
    assert!(permit.is_permitted("https://example.org/doc#top").unwrap());
    assert!(!permit.is_permitted("https://example.org/other").unwrap());
}

#[test]
fn fake_actors_resolve_registered_callers_only() {
    let actors = FakeActors::new();
    actors.register("me", Actor::User);
    actors.register("scout", Actor::agent("scout", AccessLevel::Read).unwrap());
    assert_eq!(actors.resolve("me").unwrap(), Actor::User);
    assert!(!actors.resolve("scout").unwrap().may_propose());
    assert!(matches!(
        actors.resolve("stranger"),
        Err(PortError::NotFound {
            port: "ActorPort",
            ..
        })
    ));
}

#[test]
fn memory_blobs_count_every_write_so_a_test_can_assert_that_none_happened() {
    let blobs = MemoryBlobs::new();
    assert_eq!(blobs.writes(), 0);
    let id = blobs.put(b"full copy").unwrap();
    blobs.put(b"full copy").unwrap();
    assert_eq!(blobs.writes(), 2, "a repeated write is still a write");
    assert_eq!(blobs.len(), 1);
    blobs.get(&id).unwrap();
    blobs.exists(&id).unwrap();
    blobs.delete(&id).unwrap();
    assert_eq!(blobs.writes(), 2, "reads and deletes are no writes");
}

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn scripted_fetch_reads_a_repository_file_at_a_revision_only_as_scripted() {
    let fetch = ScriptedFetch::new();
    let lib = RepositoryPath::parse("src/lib.rs").unwrap();
    let other = RepositoryPath::parse("src/main.rs").unwrap();
    fetch.respond_file(
        "https://example.org/repo",
        COMMIT,
        &lib,
        page("fn lib() {}"),
    );
    let got = fetch
        .fetch_file_at_revision("https://example.org/repo", COMMIT, &lib)
        .unwrap();
    assert_eq!(got.bytes, b"fn lib() {}");
    // Another file, another revision or the plain locator are other questions.
    let other_commit = "1123456789abcdef0123456789abcdef01234567";
    for (revision, path) in [(COMMIT, &other), (other_commit, &lib)] {
        assert!(matches!(
            fetch.fetch_file_at_revision("https://example.org/repo", revision, path),
            Err(PortError::NotFound {
                port: "FetchPort",
                ..
            })
        ));
    }
    assert!(fetch.fetch("https://example.org/repo").is_err());
    fetch.fail_file(
        "https://example.org/repo",
        COMMIT,
        &lib,
        PortError::Failed {
            port: "FetchPort",
            detail: "unreachable".into(),
        },
    );
    assert!(matches!(
        fetch.fetch_file_at_revision("https://example.org/repo", COMMIT, &lib),
        Err(PortError::Failed { .. })
    ));
}

#[test]
fn scripted_fetch_records_file_reads_with_their_revision_and_path() {
    let fetch = ScriptedFetch::new();
    let lib = RepositoryPath::parse("src/lib.rs").unwrap();
    let _ = fetch.fetch_file_at_revision("https://example.org/repo", COMMIT, &lib);
    let _ = fetch.fetch("https://example.org/page");
    assert_eq!(
        fetch.calls(),
        vec!["https://example.org/repo", "https://example.org/page"]
    );
    assert_eq!(
        fetch.file_calls(),
        vec![(
            "https://example.org/repo".to_owned(),
            COMMIT.to_owned(),
            "src/lib.rs".to_owned()
        )]
    );
}
