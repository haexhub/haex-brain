use std::sync::atomic::{AtomicUsize, Ordering};

use brain_core::ids::ExtractionFingerprint;
use brain_core::ports::FetchMetadata;
use brain_core::ports_fakes::{FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};
use brain_core::quote::NORMALIZER_VERSION;

use super::*;

const DEVICE: &str = "laptop";
const COMMIT: &str = "3f2a9c1e5b7d4a6f8e0c2b4d6f8a0c2e4b6d8f0a";

/// Counts puts and can be told to fail or to answer with a wrong hash.
#[derive(Default)]
struct CountingBlobs {
    inner: MemoryBlobs,
    puts: AtomicUsize,
    fail_on_put: Option<usize>,
    wrong_hash: bool,
}

impl BlobPort for CountingBlobs {
    fn put(&self, bytes: &[u8]) -> PortResult<BlobId> {
        let number = self.puts.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_on_put == Some(number) {
            return Err(PortError::Failed {
                port: "BlobPort",
                detail: "disk full".into(),
            });
        }
        let id = self.inner.put(bytes)?;
        Ok(if self.wrong_hash {
            BlobId::of(b"something else")
        } else {
            id
        })
    }

    fn get(&self, id: &BlobId) -> PortResult<Vec<u8>> {
        self.inner.get(id)
    }

    fn exists(&self, id: &BlobId) -> PortResult<bool> {
        self.inner.exists(id)
    }

    fn delete(&self, id: &BlobId) -> PortResult<()> {
        self.inner.delete(id)
    }
}

struct World {
    permit: FakePermit,
    fetch: ScriptedFetch,
    blobs: CountingBlobs,
    clock: FixedClock,
}

impl World {
    fn new() -> Self {
        Self::with_blobs(CountingBlobs::default())
    }

    fn with_blobs(blobs: CountingBlobs) -> Self {
        Self {
            permit: FakePermit::new(),
            fetch: ScriptedFetch::new(),
            blobs,
            clock: FixedClock::new(Timestamp::from_unix_seconds(1_700_000_000)),
        }
    }

    fn archiver<'a>(&'a self, device: &'a str) -> Archiver<'a> {
        Archiver {
            permit: &self.permit,
            fetch: &self.fetch,
            blobs: &self.blobs,
            clock: &self.clock,
            device,
        }
    }

    fn puts(&self) -> usize {
        self.blobs.puts.load(Ordering::SeqCst)
    }
}

fn retrieved(fetched: Fetched) -> Retrieved {
    Retrieved {
        fetched,
        at: Timestamp::from_unix_seconds(1_700_000_000),
    }
}

fn fetched(bytes: &[u8]) -> Fetched {
    Fetched {
        bytes: bytes.to_vec(),
        metadata: FetchMetadata {
            retrieved_from: "https://example.org/page".into(),
            content_type: Some("text/html".into()),
            revision: None,
        },
    }
}

/// Text read from the bytes as they are, as for a plain text file.
fn plain(bytes: &[u8]) -> Reading {
    text(std::str::from_utf8(bytes).unwrap(), "plain/1")
}

fn text(text: &str, extractor_version: &str) -> Reading {
    Reading {
        text: text.into(),
        extractor_version: extractor_version.into(),
        path: None,
        page_starts: None,
    }
}

fn source(known: &[SourceVersionId]) -> SourceRef<'_> {
    SourceRef {
        id: SourceId::from_uuid(uuid_of(7)),
        locator: "https://example.org/page",
        known_versions: known,
        keep_full_copy: false,
    }
}

fn kept(known: &[SourceVersionId]) -> SourceRef<'_> {
    SourceRef {
        keep_full_copy: true,
        ..source(known)
    }
}

fn uuid_of(n: u8) -> uuid::Uuid {
    uuid::Uuid::from_bytes([n; 16])
}

fn new_version(fetch: &SourceFetch) -> &ArchivedVersion {
    match &fetch.version {
        Archived::New(version) => version,
        Archived::Unchanged(id) => panic!("expected a new version, got unchanged {id}"),
    }
}

#[test]
fn new_content_becomes_a_fingerprinted_version_and_nothing_is_stored() {
    let world = World::new();
    let fetch = world
        .archiver(DEVICE)
        .store(
            &source(&[]),
            retrieved(fetched(b"<p>hello</p>")),
            text("hello", "html/1"),
        )
        .unwrap();
    let version = new_version(&fetch);
    let hash = BlobId::of(b"<p>hello</p>");
    assert_eq!(
        version.id,
        SourceVersionId::derive(&SourceId::from_uuid(uuid_of(7)), &hash)
    );
    assert_eq!(version.source_id, SourceId::from_uuid(uuid_of(7)));
    assert_eq!(version.archive_hash, hash);
    assert_eq!(version.byte_size, Some(12));
    assert_eq!(
        version.retrieved_at,
        Timestamp::from_unix_seconds(1_700_000_000)
    );
    assert_eq!(version.retrieved_from, "https://example.org/page");
    assert_eq!(version.content_type.as_deref(), Some("text/html"));
    assert_eq!(version.acquired_on_device, DEVICE);
    assert_eq!(version.revision, None);
    assert_eq!(version.page_count, None);
    assert_eq!(fetch.full_copy, None);
    assert_eq!(world.puts(), 0);
}

#[test]
fn the_extraction_is_fingerprinted_and_its_text_returned_in_memory() {
    let world = World::new();
    let fetch = world
        .archiver(DEVICE)
        .store(
            &source(&[]),
            retrieved(fetched(b"<p>Die  Masse</p>")),
            text("Die  Masse", "html/1"),
        )
        .unwrap();
    let extraction = &fetch.extraction;
    let expected = ExtractionFingerprint::new(
        BlobId::of("Die Masse".as_bytes()),
        "html/1",
        NORMALIZER_VERSION,
    )
    .unwrap();
    assert_eq!(extraction.fingerprint, expected);
    assert_eq!(
        extraction.id,
        SourceExtractionId::derive(&fetch.version.id(), None, &expected)
    );
    assert_eq!(extraction.text.original(), "Die  Masse");
    assert_eq!(extraction.path, None);
}

#[test]
fn an_identical_refetch_is_the_same_version_and_still_yields_its_text() {
    let world = World::new();
    let first = world
        .archiver(DEVICE)
        .store(&source(&[]), retrieved(fetched(b"same")), plain(b"same"))
        .unwrap();
    world.clock.advance_seconds(3600);
    let again = world
        .archiver(DEVICE)
        .store(
            &source(&[first.version.id()]),
            retrieved(fetched(b"same")),
            plain(b"same"),
        )
        .unwrap();
    assert_eq!(again.version, Archived::Unchanged(first.version.id()));
    assert_eq!(again.extraction, first.extraction);
    assert_eq!(world.puts(), 0);
}

#[test]
fn a_changed_refetch_is_a_new_version() {
    let world = World::new();
    let first = world
        .archiver(DEVICE)
        .store(&source(&[]), retrieved(fetched(b"first")), plain(b"first"))
        .unwrap();
    let mut later = retrieved(fetched(b"second"));
    later.at = Timestamp::from_unix_seconds(1_700_000_060);
    let second = world
        .archiver(DEVICE)
        .store(&source(&[first.version.id()]), later, plain(b"second"))
        .unwrap();
    assert_ne!(first.version.id(), second.version.id());
    assert_ne!(first.extraction.id, second.extraction.id);
    assert_eq!(
        new_version(&second).retrieved_at,
        Timestamp::from_unix_seconds(1_700_000_060)
    );
}

#[test]
fn content_that_returns_to_an_earlier_state_is_that_earlier_version() {
    let world = World::new();
    let archiver = world.archiver(DEVICE);
    let a = archiver
        .store(&source(&[]), retrieved(fetched(b"a")), plain(b"a"))
        .unwrap()
        .version
        .id();
    let b = archiver
        .store(&source(&[a]), retrieved(fetched(b"b")), plain(b"b"))
        .unwrap()
        .version
        .id();
    let back = archiver
        .store(&source(&[a, b]), retrieved(fetched(b"a")), plain(b"a"))
        .unwrap();
    assert_eq!(back.version, Archived::Unchanged(a));
}

#[test]
fn the_same_bytes_under_another_source_are_another_version() {
    let world = World::new();
    let archiver = world.archiver(DEVICE);
    let one = archiver
        .store(
            &source(&[]),
            retrieved(fetched(b"shared")),
            plain(b"shared"),
        )
        .unwrap();
    let other = SourceRef {
        id: SourceId::from_uuid(uuid_of(8)),
        locator: "https://example.org/mirror",
        known_versions: &[],
        keep_full_copy: false,
    };
    let two = archiver
        .store(&other, retrieved(fetched(b"shared")), plain(b"shared"))
        .unwrap();
    assert_ne!(one.version.id(), two.version.id());
    assert_eq!(new_version(&two).archive_hash, BlobId::of(b"shared"));
}

#[test]
fn a_full_copy_stores_the_original_and_the_differing_text_once() {
    let world = World::new();
    let fetch = world
        .archiver(DEVICE)
        .store(
            &kept(&[]),
            retrieved(fetched(b"%PDF-1.5 ...")),
            text("Schwarzschild radius", "pdf-extract 0.12"),
        )
        .unwrap();
    let copy = fetch.full_copy.expect("a full copy was requested");
    assert_eq!(
        copy.original,
        BlobRef {
            hash: BlobId::of(b"%PDF-1.5 ..."),
            size: 12
        }
    );
    assert_eq!(
        copy.text,
        Some(BlobRef {
            hash: BlobId::of(b"Schwarzschild radius"),
            size: 20
        })
    );
    assert_eq!(world.puts(), 2);
    assert_eq!(
        world.blobs.get(&copy.original.hash).unwrap(),
        b"%PDF-1.5 ..."
    );
    assert_eq!(
        world
            .blobs
            .get(&BlobId::of(b"Schwarzschild radius"))
            .unwrap(),
        b"Schwarzschild radius"
    );
}

#[test]
fn a_text_equal_to_the_original_is_not_stored_a_second_time() {
    let world = World::new();
    let fetch = world
        .archiver(DEVICE)
        .store(&kept(&[]), retrieved(fetched(b"plain")), plain(b"plain"))
        .unwrap();
    let copy = fetch.full_copy.unwrap();
    assert_eq!(copy.text, None);
    assert_eq!(world.puts(), 1);
}

#[test]
fn a_full_copy_requested_later_is_made_from_an_equal_refetch() {
    let world = World::new();
    let first = world
        .archiver(DEVICE)
        .store(
            &source(&[]),
            retrieved(fetched(b"page")),
            text("Page", "h/1"),
        )
        .unwrap();
    assert_eq!(world.puts(), 0);
    let known = [first.version.id()];
    let again = world
        .archiver(DEVICE)
        .store(
            &kept(&known),
            retrieved(fetched(b"page")),
            text("Page", "h/1"),
        )
        .unwrap();
    assert_eq!(again.version, Archived::Unchanged(first.version.id()));
    assert!(again.full_copy.is_some());
    assert_eq!(world.puts(), 2);
}

#[test]
fn a_repository_file_is_versioned_by_its_commit_and_never_copied() {
    let world = World::new();
    let mut file = fetched(b"export const c = 299792458;\n");
    file.metadata.revision = Some(COMMIT.into());
    let path = RepositoryPath::parse("src/lib.js").unwrap();
    let reading = Reading {
        path: Some(path.clone()),
        ..plain(b"export const c = 299792458;\n")
    };
    let fetch = world
        .archiver(DEVICE)
        .store(&kept(&[]), retrieved(file), reading)
        .unwrap();
    let version = new_version(&fetch);
    let hash = BlobId::of_repository_commit("https://example.org/page", COMMIT).unwrap();
    assert_eq!(version.archive_hash, hash);
    assert_eq!(version.revision.as_deref(), Some(COMMIT));
    assert_eq!(version.byte_size, None);
    assert_eq!(version.content_type, None);
    assert_eq!(fetch.extraction.path, Some(path.clone()));
    assert_eq!(
        fetch.extraction.id,
        SourceExtractionId::derive(&version.id, Some(&path), &fetch.extraction.fingerprint)
    );
    assert_eq!(fetch.full_copy, None);
    assert_eq!(world.puts(), 0);
}

#[test]
fn blank_or_missing_details_are_refused_before_anything_is_stored() {
    let blank_origin = {
        let mut blank = fetched(b"x");
        blank.metadata.retrieved_from = " ".into();
        blank
    };
    for (device, fetched, reading) in [
        ("  ", fetched(b"x"), plain(b"x")),
        (DEVICE, blank_origin, plain(b"x")),
        (DEVICE, fetched(b"%PDF"), text("words", "")),
        // A repository file whose fetch names no revision.
        (
            DEVICE,
            fetched(b"x"),
            Reading {
                path: Some(RepositoryPath::parse("a.txt").unwrap()),
                ..plain(b"x")
            },
        ),
    ] {
        let world = World::new();
        let error = world
            .archiver(device)
            .store(&kept(&[]), retrieved(fetched), reading)
            .unwrap_err();
        assert!(matches!(error, SourcesError::Invalid(_)), "{error:?}");
        assert_eq!(world.puts(), 0);
    }
}

#[test]
fn a_blob_port_that_answers_with_another_hash_yields_no_version() {
    let world = World::with_blobs(CountingBlobs {
        wrong_hash: true,
        ..CountingBlobs::default()
    });
    let error = world
        .archiver(DEVICE)
        .store(&kept(&[]), retrieved(fetched(b"x")), plain(b"x"))
        .unwrap_err();
    assert!(
        matches!(
            error,
            SourcesError::Port(PortError::Failed {
                port: "BlobPort",
                ..
            })
        ),
        "{error:?}"
    );
}

#[test]
fn a_failing_text_put_yields_no_version_and_names_the_cause() {
    let world = World::with_blobs(CountingBlobs {
        fail_on_put: Some(2),
        ..CountingBlobs::default()
    });
    let error = world
        .archiver(DEVICE)
        .store(&kept(&[]), retrieved(fetched(b"%PDF")), text("words", "v1"))
        .unwrap_err();
    assert_eq!(
        error,
        SourcesError::Port(PortError::Failed {
            port: "BlobPort",
            detail: "disk full".into()
        })
    );
}

#[test]
fn fetching_checks_permission_before_the_fetch_port() {
    let world = World::new();
    world
        .fetch
        .respond("https://example.org/page", fetched(b"x"));
    let error = world
        .archiver(DEVICE)
        .fetch_permitted("https://example.org/page")
        .unwrap_err();
    assert_eq!(
        error,
        SourcesError::Port(PortError::NotPermitted {
            locator: "https://example.org/page".into()
        })
    );
    assert!(world.fetch.calls().is_empty());
    world.permit.allow("https://example.org/page");
    let got = world
        .archiver(DEVICE)
        .fetch_permitted("https://example.org/page")
        .unwrap();
    assert_eq!(got.fetched.bytes, b"x");
    assert_eq!(got.at, world.clock.now());
    assert_eq!(world.fetch.calls(), vec!["https://example.org/page"]);
}
