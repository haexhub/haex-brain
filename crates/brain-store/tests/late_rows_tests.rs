//! Content that reaches a device behind its permanent removal (FR-061): the other device cited,
//! copied or extracted the version before it knew of the removal. Applying the pending removals
//! removes it for good, on every device.

mod common;

use brain_core::actor::Actor;
use brain_core::ids::SourceVersionId;
use brain_core::intake::Content;
use brain_core::ports::BlobPort;
use brain_core::ports_fakes::{FixedClock, MemoryBlobs};
use brain_store::db::Transactions;
use brain_store::history_removal::{
    apply_pending_removals, dangling_references, remove_permanently, ApplyReport, OwnerRemoval,
    RemovalTarget,
};
use brain_store::source_repo;
use brain_store::wiki_repo::{self, NewRendering, NewRevision, QuoteRef, Recorded};
use brain_store::StoreError;
use common::fixtures::*;
use common::opinions::*;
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

fn apply(test: &TestDb, blobs: &MemoryBlobs, device: &str) -> ApplyReport {
    apply_pending_removals(test, blobs, device, &FixedClock::new(at(4_000_000))).unwrap()
}

/// Two devices that hold one version; the first then removes it while the second is offline.
fn removed_on_one() -> (TestDb, TestDb, SourceVersionId) {
    let (a, version) = seeded();
    a.write(|tx| source_repo::set_keep_full_copy(tx, source_id(10), true))
        .unwrap();
    add_structured_claim(&a, version, 100, 0.5);
    let b = replica("late-rows");
    sync(&a, &b);
    remove(&a, RemovalTarget::SourceVersion(version));
    (a, b, version)
}

fn assert_removed(test: &TestDb, claim: u128) {
    let quotes = test
        .read(|db| wiki_repo::quotes_of_claim(db, claim_id(claim)))
        .unwrap();
    let [QuoteRef::Removed(marker)] = &quotes[..] else {
        panic!("{quotes:?}");
    };
    assert_eq!(
        (marker.reason.as_str(), marker.removed_at),
        ("asked", at(3_000_000))
    );
}

fn assert_nothing_left(test: &TestDb) {
    for table in [
        "source_version",
        "quote",
        "quote_check",
        "source_extraction",
        "full_copy",
        "full_copy_extraction",
    ] {
        assert_eq!(test.rows(table), 0, "{table}");
    }
    let drafts = test.count(
        "SELECT count(*) FROM proposal WHERE claim_draft <> '{}'",
        &[],
    );
    assert_eq!(drafts, 0, "a draft holds the words of the source");
    assert_eq!(test.read(|db| dangling_references(db)).unwrap(), Vec::new());
}

#[test]
fn a_late_quote_is_erased_when_the_pending_removals_are_applied() {
    let (a, b, version) = removed_on_one();
    // Another passage than the removal knew of, which has no record of its own yet.
    let mut draft = free_text_position(version, 101);
    draft.quotes[0].text = OTHER_QUOTE.into();
    record(&b, 7, &integrated(version, draft, &[])).unwrap();
    sync(&b, &a);
    assert_eq!(a.rows("quote"), 1, "its text arrived");

    apply(&a, &MemoryBlobs::new(), DEVICE);

    assert_nothing_left(&a);
    assert_removed(&a, 101);
    // Both devices write the same records, and a second run finds nothing to do.
    sync(&a, &b);
    apply(&b, &MemoryBlobs::new(), OTHER_DEVICE);
    assert_nothing_left(&b);
    assert_removed(&b, 101);
    let markers = a.rows("removed_content");
    sync(&b, &a);
    apply(&a, &MemoryBlobs::new(), DEVICE);
    assert_eq!(
        (a.rows("removed_content"), b.rows("removed_content")),
        (markers, markers)
    );
}

#[test]
fn a_late_quote_of_a_new_extraction_reads_removed_and_is_erased_with_it() {
    let (a, b, version) = removed_on_one();
    let text = "Ganz neu gelesen: Pendel sind schön. Ende.";
    add_extraction(&b, version, text);
    let mut draft = free_text_position(version, 101);
    draft.quotes[0].source_extraction = extraction_of(version, text);
    draft.quotes[0].text = "Pendel sind schön.".into();
    let proposal = integrated_in(version, text, draft, &[]);
    record_in(&b, 7, &proposal, text).unwrap();
    sync(&b, &a);
    assert_eq!(a.rows("source_extraction"), 1);
    assert_removed(&a, 101);

    apply(&a, &MemoryBlobs::new(), DEVICE);

    assert_nothing_left(&a);
    assert_removed(&a, 101);
}

#[test]
fn the_file_of_a_late_full_copy_is_deleted() {
    let (a, b, version) = removed_on_one();
    let hash = add_full_copy(&b, version, SOURCE_TEXT.as_bytes());
    sync(&b, &a);
    let blobs = MemoryBlobs::new();
    blobs.put(SOURCE_TEXT.as_bytes()).unwrap();

    let report = apply(&a, &blobs, DEVICE);

    assert_eq!(report.deleted, std::slice::from_ref(&hash));
    assert!(!blobs.exists(&hash).unwrap());
    assert_nothing_left(&a);
}

#[test]
fn a_late_rendering_of_a_removed_revision_is_erased() {
    let (a, version) = seeded();
    add_structured_claim(&a, version, 100, 0.5);
    let first = a
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap()
        .id;
    let b = replica("late-rendering");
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
                author: wiki_repo::Author::User,
                reason: "corrected",
                at: at(2_000_000),
            },
        )
    })
    .unwrap();
    sync(&a, &b);
    remove(&a, RemovalTarget::ClaimRevision(first));
    b.write(|tx| {
        wiki_repo::add_rendering(
            tx,
            &NewRendering {
                id: uuid(77),
                revision_id: first,
                text: "Das Pendel wiegt ein halbes Kilogramm.",
                language: "de",
                model_record_id: None,
            },
        )
    })
    .unwrap();
    sync(&b, &a);
    assert_eq!(a.rows("rendering"), 1);

    apply(&a, &MemoryBlobs::new(), DEVICE);

    assert_eq!(a.rows("rendering"), 0);
}

#[test]
fn a_version_the_other_device_fetched_by_itself_is_erased() {
    let (a, version) = seeded();
    remove(&a, RemovalTarget::SourceVersion(version));
    // The other device never received the version. Its own rows have the same ids, which are
    // derived from the content, and are newer than the removal.
    let b = replica("late-version");
    seed_wiki(&b);
    assert_eq!(seed_source(&b), version);
    add_structured_claim(&b, version, 100, 0.5);
    sync(&b, &a);
    assert_eq!(a.rows("source_version"), 1, "the version came back");

    apply(&a, &MemoryBlobs::new(), DEVICE);

    assert_nothing_left(&a);
    assert_removed(&a, 100);
}

#[test]
fn a_late_draft_that_repeats_a_removed_revision_is_erased() {
    let (a, version) = seeded();
    add_opinion(&a, version, 1, "Erste Fassung.", "Anna");
    let b = replica("late-draft");
    sync(&a, &b);
    let first = correct_opinion(&a, 1, 9_001, "Zweite Fassung.", "Anna");
    remove(&a, RemovalTarget::ClaimRevision(first));
    // Both support the claim: one as the other device still knows it, one as it reads now.
    let late = add_opinion(&b, version, 2, "Erste Fassung.", "Anna");
    let current = add_opinion(&a, version, 3, "Zweite Fassung.", "Anna");
    let attached = Recorded::AttachedSupport { to: claim_id(1) };
    assert_eq!([late, current], [attached.clone(), attached]);
    sync(&b, &a);
    assert!(has_draft(&a, 2), "its text arrived");

    apply(&a, &MemoryBlobs::new(), DEVICE);
    sync(&a, &b);
    apply(&b, &MemoryBlobs::new(), OTHER_DEVICE);

    for test in [&a, &b] {
        assert_eq!([1, 2, 3].map(|n| has_draft(test, n)), [false, false, true]);
        assert_eq!(test.rows("proposal_payload_removal"), 2);
    }
}

#[test]
fn words_written_anew_after_the_removal_are_emptied_again() {
    for refill in [
        "check_results = json_set(check_results, '$.released_over', json('[[\"Schwerefeld\"]]'))",
        "rejection_reason = 'Schwerefeld'",
    ] {
        let (a, b, _) = removed_on_one();
        b.write(|tx| {
            tx.execute(&format!("UPDATE proposal SET {refill}"), &[])
                .map_err(StoreError::from)
        })
        .unwrap();
        sync(&b, &a);
        let refilled = "SELECT count(*) FROM proposal
                        WHERE check_results || coalesce(rejection_reason, '') LIKE '%Schwerefeld%'";
        assert_eq!(a.count(refilled, &[]), 1, "its text arrived");

        apply(&a, &MemoryBlobs::new(), DEVICE);

        assert_eq!(a.count(refilled, &[]), 0, "{refill}");
        assert_nothing_left(&a);
    }
}
