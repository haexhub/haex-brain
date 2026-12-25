//! What two devices see once their rows meet (FR-061): brain's own triggers let the rows of the
//! other device in, whichever table haex-crdt applies first, and a removal reads the same on both.

mod common;

use brain_core::actor::Actor;
use brain_core::ids::{BlobId, RepositoryPath, SourceVersionId};
use brain_core::intake::Content;
use brain_core::package::license::LicenseStatus;
use brain_core::ports::BlobPort;
use brain_core::ports_fakes::{FixedClock, MemoryBlobs};
use brain_core::quote::{extraction_fingerprint, ExtractedText};
use brain_store::db::Transactions;
use brain_store::history_removal::{
    apply_pending_removals, dangling_references, remove_permanently, OwnerRemoval, RemovalTarget,
};
use brain_store::source_repo::{self, NewExtraction, NewSource, NewSourceVersion};
use brain_store::source_repo::{NewFullCopy, SourceKind, SourceType, StoredBlob};
use brain_store::wiki_repo::{self, Author, NewRevision, QuoteRef};
use brain_store::StoreError;
use common::fixtures::*;
use common::page_versions::{save, version_id, versions};
use common::replicas::{replica, sync};
use common::{TestDb, DEVICE, OTHER_DEVICE};

fn remove(test: &TestDb, target: RemovalTarget) {
    let request = OwnerRemoval {
        actor: &Actor::User,
        reason: "asked",
        at: at(3_000_000),
    };
    remove_permanently(test, &MemoryBlobs::new(), DEVICE, &request, target).unwrap();
}

fn new_source(n: u128, locator: &str, ty: SourceType, keep_full_copy: bool) -> NewSource<'_> {
    NewSource {
        id: source_id(n),
        locator,
        kind: SourceKind::Primary,
        ty,
        publisher_id: None,
        license: &LicenseStatus::Unknown,
        license_text_ref: None,
        keep_full_copy,
    }
}

fn new_version(n: u128, archive_hash: BlobId, revision: Option<&str>) -> NewSourceVersion<'_> {
    NewSourceVersion {
        source_id: source_id(n),
        archive_hash,
        byte_size: revision.is_none().then_some(1),
        content_type: None,
        retrieved_at: at(1),
        retrieved_from: "here",
        acquired_on_device: DEVICE,
        revision,
        page_count: None,
    }
}

#[test]
fn a_source_with_its_full_copy_reaches_the_other_device() {
    let (a, b) = (replica("copy-a"), replica("copy-b"));
    a.write(|tx| -> Result<(), StoreError> {
        source_repo::add_source(
            tx,
            &new_source(10, "file:n.txt", SourceType::TextFile, true),
        )?;
        let version =
            source_repo::add_source_version(tx, &new_version(10, BlobId::of(b"x"), None))?.id;
        let original = StoredBlob {
            hash: BlobId::of(b"x"),
            size: 1,
        };
        source_repo::add_full_copy(
            tx,
            &NewFullCopy {
                source_version: version,
                original: &original,
                texts: &[],
                requested_at: at(1),
                made_on_device: DEVICE,
            },
        )?;
        Ok(())
    })
    .unwrap();

    sync(&a, &b);

    assert_eq!(b.rows("full_copy"), 1);
}

#[test]
fn a_repository_extraction_reaches_the_other_device() {
    let (a, b) = (replica("repo-a"), replica("repo-b"));
    let revision = "a".repeat(40);
    a.write(|tx| -> Result<(), StoreError> {
        source_repo::add_source(
            tx,
            &new_source(
                11,
                "https://example.org/r.git",
                SourceType::Repository,
                false,
            ),
        )?;
        let locator = source_repo::source(tx, source_id(11))?.locator;
        let hash = BlobId::of_repository_commit(&locator, &revision)?;
        let version =
            source_repo::add_source_version(tx, &new_version(11, hash, Some(&revision)))?.id;
        source_repo::add_extraction(
            tx,
            &NewExtraction {
                source_version: version,
                path: Some(&RepositoryPath::parse("a.rs")?),
                fingerprint: &extraction_fingerprint(&ExtractedText::new("abc"), EXTRACTOR)
                    .unwrap(),
            },
        )?;
        Ok(())
    })
    .unwrap();

    sync(&a, &b);

    assert_eq!(b.rows("source_extraction"), 1);
}

#[test]
fn a_removed_source_version_goes_on_the_other_device_too() {
    let (a, version) = seeded();
    add_structured_claim(&a, version, 100, 0.5);
    let b = replica("source-b");
    sync(&a, &b);
    assert_eq!(b.rows("quote"), 1);

    remove(&a, RemovalTarget::SourceVersion(version));
    sync(&a, &b);

    for table in ["source_version", "source_extraction", "quote"] {
        assert_eq!(b.rows(table), 0, "{table}");
    }
    assert!(matches!(&quotes(&b, 100)[..], [QuoteRef::Removed(_)]));
}

#[test]
fn a_removed_claim_revision_is_scrubbed_on_the_other_device_too() {
    let (a, version) = seeded();
    add_structured_claim(&a, version, 100, 0.5);
    let first = a
        .read(|db| wiki_repo::revisions(db, claim_id(100)))
        .unwrap()[0]
        .id;
    a.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id: uuid(9),
                claim_id: claim_id(100),
                parent: Some(first),
                content: &Content::Structured(pendulum(0.7)),
                position: None,
                author: Author::User,
                reason: "corrected",
                at: at(2_000_000),
            },
        )
    })
    .unwrap();
    let b = replica("revision-b");
    sync(&a, &b);

    remove(&a, RemovalTarget::ClaimRevision(first));
    sync(&a, &b);

    let scrubbed: Option<String> = b.one(
        "SELECT text FROM claim_revision WHERE id = ?1",
        &[&first.to_string()],
    );
    assert_eq!(scrubbed, None);
    assert_eq!(b.rows("structured_value"), 1, "the current revision's");
}

#[test]
fn a_removed_page_version_is_scrubbed_on_the_other_device_too() {
    let (a, b) = (replica("page-a"), replica("page-b"));
    seed_wiki(&a);
    save(&a, page_id(PAGE), 1, &[], "Erster Text.").unwrap();
    save(&a, page_id(PAGE), 2, &[1], "Zweiter Text.").unwrap();
    sync(&a, &b);

    remove(&a, RemovalTarget::PageVersion(version_id(1)));
    sync(&a, &b);

    let texts: Vec<_> = versions(&b, page_id(PAGE))
        .into_iter()
        .filter_map(|version| version.text)
        .collect();
    assert_eq!(texts, ["Zweiter Text."]);
}

/// Synchronising must not open brain's own write path: there the rules hold.
#[test]
fn a_local_delete_without_a_removal_record_is_still_refused() {
    let (test, version) = seeded();
    add_structured_claim(&test, version, 100, 0.5);
    let error = test.execute("DELETE FROM quote", &[]).unwrap_err();
    assert!(error.to_string().contains("append-only"), "{error}");
}

fn quotes(test: &TestDb, claim: u128) -> Vec<QuoteRef> {
    test.read(|db| wiki_repo::quotes_of_claim(db, claim_id(claim)))
        .unwrap()
}

/// One device removes the version while the other, offline, cites a new passage of it.
#[test]
fn a_quote_that_arrives_after_its_version_was_removed_reads_removed() {
    let (a, version) = seeded();
    add_structured_claim(&a, version, 100, 0.5);
    let b = replica("late-b");
    sync(&a, &b);
    let mut draft = free_text_position(version, 101);
    draft.quotes[0].text = OTHER_QUOTE.into();
    record(&b, 7, &integrated(version, draft, &[])).unwrap();
    remove(&a, RemovalTarget::SourceVersion(version));

    sync(&b, &a);

    let cited = quotes(&a, 101);
    let [QuoteRef::Removed(marker)] = &cited[..] else {
        panic!("the late quote reads removed: {cited:?}");
    };
    assert_eq!(marker.reason, "asked");
    assert_eq!(a.read(|db| dangling_references(db)).unwrap(), Vec::new());
}

/// Two versions share their bytes. Each removal is recorded with the hash, so a device that only
/// ever sees the rows can still find the file.
#[test]
fn removing_both_versions_that_share_a_file_removes_the_file_on_the_other_device() {
    let (a, version) = seeded();
    a.write(|tx| source_repo::set_keep_full_copy(tx, source_id(10), true))
        .unwrap();
    let hash = add_full_copy(&a, version, SOURCE_TEXT.as_bytes());
    let other: SourceVersionId = {
        let source = add_kept_source(&a, 11, "file:copy.txt");
        add_version(&a, source, SOURCE_TEXT.as_bytes())
    };
    add_full_copy(&a, other, SOURCE_TEXT.as_bytes());
    let b = replica("shared-b");
    sync(&a, &b);
    let blobs = MemoryBlobs::new();
    blobs.put(SOURCE_TEXT.as_bytes()).unwrap();

    remove(&a, RemovalTarget::SourceVersion(version));
    remove(&a, RemovalTarget::SourceVersion(other));
    assert_eq!(a.rows("removed_content_blob"), 2, "one per version");
    sync(&a, &b);
    let clock = FixedClock::new(at(4_000_000));
    apply_pending_removals(&b, &blobs, OTHER_DEVICE, &clock).unwrap();

    assert!(!blobs.exists(&hash).unwrap());
}
