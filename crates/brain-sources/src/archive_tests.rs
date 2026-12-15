use std::sync::atomic::{AtomicUsize, Ordering};

use brain_core::ports::FetchMetadata;
use brain_core::ports_fakes::{FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};

use super::*;

const DEVICE: &str = "laptop";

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

fn source(known: &[SourceVersionId]) -> SourceRef<'_> {
    SourceRef {
        id: SourceId::from_uuid(uuid_of(7)),
        locator: "https://example.org/page",
        known_versions: known,
    }
}

fn uuid_of(n: u8) -> uuid::Uuid {
    uuid::Uuid::from_bytes([n; 16])
}

fn new_version(archived: Archived) -> ArchivedVersion {
    match archived {
        Archived::New(version) => *version,
        Archived::Unchanged(id) => panic!("expected a new version, got unchanged {id}"),
    }
}

#[test]
fn new_content_becomes_a_version_with_its_retrieval_details() {
    let world = World::new();
    let version = new_version(
        world
            .archiver(DEVICE)
            .store(&source(&[]), retrieved(fetched(b"<p>hello</p>")), None)
            .unwrap(),
    );
    let hash = BlobId::of(b"<p>hello</p>");
    assert_eq!(
        version.id,
        SourceVersionId::derive(&SourceId::from_uuid(uuid_of(7)), &hash)
    );
    assert_eq!(version.source_id, SourceId::from_uuid(uuid_of(7)));
    assert_eq!(version.archive_hash, hash);
    assert_eq!(version.original, BlobRef { hash, size: 12 });
    assert_eq!(version.text, None);
    assert_eq!(
        version.retrieved_at,
        Timestamp::from_unix_seconds(1_700_000_000)
    );
    assert_eq!(version.retrieved_from, "https://example.org/page");
    assert_eq!(version.content_type.as_deref(), Some("text/html"));
    assert_eq!(version.acquired_on_device, DEVICE);
    assert_eq!(version.revision, None);
    assert_eq!(version.extractor_version, None);
    assert_eq!(
        world.blobs.get(&version.archive_hash).unwrap(),
        b"<p>hello</p>"
    );
}

#[test]
fn an_identical_refetch_is_no_new_version_and_stores_nothing() {
    let world = World::new();
    let first = new_version(
        world
            .archiver(DEVICE)
            .store(&source(&[]), retrieved(fetched(b"same")), None)
            .unwrap(),
    );
    world.clock.advance_seconds(3600);
    let again = world
        .archiver(DEVICE)
        .store(&source(&[first.id]), retrieved(fetched(b"same")), None)
        .unwrap();
    assert_eq!(again, Archived::Unchanged(first.id));
    assert_eq!(world.puts(), 1);
}

#[test]
fn a_changed_refetch_is_a_new_version_and_the_old_bytes_stay() {
    let world = World::new();
    let first = new_version(
        world
            .archiver(DEVICE)
            .store(&source(&[]), retrieved(fetched(b"first")), None)
            .unwrap(),
    );
    let mut later = retrieved(fetched(b"second"));
    later.at = Timestamp::from_unix_seconds(1_700_000_060);
    let second = new_version(
        world
            .archiver(DEVICE)
            .store(&source(&[first.id]), later, None)
            .unwrap(),
    );
    assert_ne!(first.id, second.id);
    assert_eq!(
        second.retrieved_at,
        Timestamp::from_unix_seconds(1_700_000_060)
    );
    assert_eq!(world.blobs.get(&first.archive_hash).unwrap(), b"first");
    assert_eq!(world.blobs.get(&second.archive_hash).unwrap(), b"second");
}

#[test]
fn content_that_returns_to_an_earlier_state_is_that_earlier_version() {
    let world = World::new();
    let archiver = world.archiver(DEVICE);
    let a = archiver
        .store(&source(&[]), retrieved(fetched(b"a")), None)
        .unwrap()
        .id();
    let b = archiver
        .store(&source(&[a]), retrieved(fetched(b"b")), None)
        .unwrap()
        .id();
    let back = archiver
        .store(&source(&[a, b]), retrieved(fetched(b"a")), None)
        .unwrap();
    assert_eq!(back, Archived::Unchanged(a));
}

#[test]
fn the_same_bytes_under_another_source_are_another_version_sharing_the_blob() {
    let world = World::new();
    let archiver = world.archiver(DEVICE);
    let one = archiver
        .store(&source(&[]), retrieved(fetched(b"shared")), None)
        .unwrap();
    let other = SourceRef {
        id: SourceId::from_uuid(uuid_of(8)),
        locator: "https://example.org/mirror",
        known_versions: &[],
    };
    let two = new_version(
        archiver
            .store(&other, retrieved(fetched(b"shared")), None)
            .unwrap(),
    );
    assert_ne!(one.id(), two.id);
    assert_eq!(two.archive_hash, BlobId::of(b"shared"));
    assert_eq!(world.blobs.inner.len(), 1);
}

#[test]
fn extracted_text_is_kept_next_to_the_original() {
    let world = World::new();
    let text = PdfText {
        text: "Schwarzschild radius".into(),
        extractor_version: "pdf-extract 0.12".into(),
        page_starts: None,
    };
    let version = new_version(
        world
            .archiver(DEVICE)
            .store(
                &source(&[]),
                retrieved(fetched(b"%PDF-1.5 ...")),
                Some(text),
            )
            .unwrap(),
    );
    let text_blob = version.text.expect("text blob");
    assert_eq!(text_blob.hash, BlobId::of(b"Schwarzschild radius"));
    assert_eq!(text_blob.size, 20);
    assert_eq!(version.archive_hash, BlobId::of(b"%PDF-1.5 ..."));
    assert_eq!(
        version.extractor_version.as_deref(),
        Some("pdf-extract 0.12")
    );
    assert_eq!(
        world.blobs.get(&text_blob.hash).unwrap(),
        b"Schwarzschild radius"
    );
}

#[test]
fn a_blank_device_label_is_refused_before_anything_is_stored() {
    let world = World::new();
    let error = world
        .archiver("  ")
        .store(&source(&[]), retrieved(fetched(b"x")), None)
        .unwrap_err();
    assert!(matches!(error, SourcesError::Invalid(_)), "{error:?}");
    assert_eq!(world.puts(), 0);
}

#[test]
fn a_blank_retrieval_origin_is_refused_before_anything_is_stored() {
    let world = World::new();
    let mut blank = fetched(b"x");
    blank.metadata.retrieved_from = " ".into();
    let error = world
        .archiver(DEVICE)
        .store(&source(&[]), retrieved(blank), None)
        .unwrap_err();
    assert!(matches!(error, SourcesError::Invalid(_)), "{error:?}");
    assert_eq!(world.puts(), 0);
}

#[test]
fn a_blank_extractor_version_is_refused_before_anything_is_stored() {
    let world = World::new();
    let text = PdfText {
        text: "words".into(),
        extractor_version: "".into(),
        page_starts: None,
    };
    let error = world
        .archiver(DEVICE)
        .store(&source(&[]), retrieved(fetched(b"%PDF")), Some(text))
        .unwrap_err();
    assert!(matches!(error, SourcesError::Invalid(_)), "{error:?}");
    assert_eq!(world.puts(), 0);
}

#[test]
fn a_blob_port_that_answers_with_another_hash_yields_no_version() {
    let world = World::with_blobs(CountingBlobs {
        wrong_hash: true,
        ..CountingBlobs::default()
    });
    let error = world
        .archiver(DEVICE)
        .store(&source(&[]), retrieved(fetched(b"x")), None)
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
    let text = PdfText {
        text: "words".into(),
        extractor_version: "v1".into(),
        page_starts: None,
    };
    let error = world
        .archiver(DEVICE)
        .store(&source(&[]), retrieved(fetched(b"%PDF")), Some(text))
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
