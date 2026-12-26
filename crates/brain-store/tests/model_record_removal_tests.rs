//! A model output goes with the content it was made from (T178, FR-061), on every device and also
//! when it arrives after the removal.

mod common;

use std::collections::BTreeSet;

use brain_core::actor::Actor;
use brain_core::conflict::{Certainty, Detector, Disagreement, Reason, Status};
use brain_core::ids::{BlobId, DisagreementId, PageVersionId, SourceVersionId};
use brain_core::intake::Content;
use brain_core::model_identity::ModelIdentity;
use brain_core::ports_fakes::{FixedClock, MemoryBlobs};
use brain_store::db::Transactions;
use brain_store::disagreement_repo::add_disagreement;
use brain_store::history_removal::{
    apply_pending_removals, remove_permanently, resolve, OwnerRemoval, Reference, RemovalOutcome,
    RemovalTarget, RemovedKind,
};
use brain_store::model_repo::{
    add_model_record, add_model_record_inputs, model_record, ModelRecord,
};
use brain_store::wiki_repo::{self, Author, NewRendering, NewRevision};
use brain_store::{StoreError, StoreResult};
use common::fixtures::*;
use common::page_versions::{save, version_id};
use common::replicas::{replica, sync};
use common::{TestDb, DEVICE};
use uuid::Uuid;

fn made_from<const N: usize>(n: u128, contents: [RemovalTarget; N]) -> ModelRecord {
    ModelRecord {
        id: uuid(n),
        actor: Actor::User,
        purpose: "read_structure".into(),
        identity: ModelIdentity::new("qwen", "3-8b", "f", "s").unwrap(),
        settings: serde_json::json!({}),
        input_fingerprint: BlobId::of(b"input"),
        made_from: BTreeSet::from(contents),
        output: format!("Ausgabe {n}"),
        at: at(2_000_000),
    }
}

fn add(test: &TestDb, record: &ModelRecord) {
    test.write(|tx| add_model_record(tx, record)).unwrap();
}

fn remove_because(test: &TestDb, target: RemovalTarget, reason: &str) -> RemovalOutcome {
    let request = OwnerRemoval {
        actor: &Actor::User,
        reason,
        at: at(3_000_000),
    };
    remove_permanently(test, &MemoryBlobs::new(), DEVICE, &request, target).unwrap()
}

fn remove(test: &TestDb, target: RemovalTarget) -> RemovalOutcome {
    remove_because(test, target, "asked")
}

fn apply(test: &TestDb) {
    let clock = FixedClock::new(at(4_000_000));
    apply_pending_removals(test, &MemoryBlobs::new(), DEVICE, &clock).unwrap();
}

fn output(test: &TestDb, n: u128) -> String {
    test.one(
        "SELECT output FROM model_record WHERE id = ?1",
        &[&uuid(n).to_string()],
    )
}

/// The output is gone, reading the record says so, and a reference to it reads "removed".
fn assert_removed(test: &TestDb, n: u128) {
    assert_eq!(output(test, n), "");
    let read = test.read(|db| model_record(db, uuid(n)));
    assert!(
        matches!(
            read,
            Err(StoreError::Removed {
                what: "model record",
                ..
            })
        ),
        "{read:?}"
    );
    let reference = test
        .read(|db| resolve(db, RemovedKind::ModelRecord, &uuid(n).to_string()))
        .unwrap();
    assert!(matches!(reference, Reference::Removed(_)), "{reference:?}");
}

/// A claim with two revisions; the first can be removed. Returns both.
fn two_revisions(test: &TestDb, version: SourceVersionId, claim: u128) -> (Uuid, Uuid) {
    add_structured_claim(test, version, claim, 0.5);
    let first = test
        .read(|db| wiki_repo::revisions(db, claim_id(claim)))
        .unwrap()[0]
        .id;
    let second = uuid(9_000 + claim);
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id: second,
                claim_id: claim_id(claim),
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
    (first, second)
}

fn try_rendering(test: &TestDb, n: u128, revision: Uuid, record: Option<u128>) -> StoreResult<()> {
    let record = record.map(|n| uuid(n).to_string());
    let rendering = NewRendering {
        id: uuid(n),
        revision_id: revision,
        text: "Die Masse beträgt 0,7 kg.",
        language: "de",
        model_record_id: record.as_deref(),
    };
    test.write(|tx| wiki_repo::add_rendering(tx, &rendering))
}

fn add_rendering(test: &TestDb, n: u128, revision: Uuid, record: Option<u128>) {
    try_rendering(test, n, revision, record).unwrap();
}

fn page(n: u128) -> RemovalTarget {
    RemovalTarget::PageVersion(version_id(n))
}

#[test]
fn an_output_goes_with_each_kind_of_content_and_the_others_stay() {
    let (test, version) = seeded();
    let (first, second) = two_revisions(&test, version, 100);
    save(&test, page_id(PAGE), 1, &[], "Erster Text.").unwrap();
    save(&test, page_id(PAGE), 2, &[1], "Zweiter Text.").unwrap();
    let targets = [
        RemovalTarget::SourceVersion(version),
        RemovalTarget::ClaimRevision(first),
        page(1),
    ];
    for (n, target) in (21..).zip(targets) {
        // Together with content that stays: one removed content is enough.
        add(&test, &made_from(n, [target, page(2)]));
    }
    let kept = [
        made_from(24, [RemovalTarget::ClaimRevision(second), page(2)]),
        made_from(25, []),
    ];
    kept.iter().for_each(|record| add(&test, record));

    for (n, target) in (21..).zip(targets) {
        assert_ne!(output(&test, n), "", "not before its content is removed");
        let removed = remove(&test, target).removed;
        let marker = removed.last().unwrap();
        assert_eq!(
            (marker.id.as_str(), marker.kind.as_str()),
            (uuid(n).to_string().as_str(), "model_record"),
            "the owner is told"
        );
        assert_removed(&test, n);
    }
    for record in kept {
        let stored = test.read(|db| model_record(db, record.id)).unwrap();
        assert_eq!(stored, record);
    }
}

#[test]
fn an_output_made_from_two_removed_contents_is_removed_once() {
    let (test, version) = seeded();
    let (first, _) = two_revisions(&test, version, 100);
    let contents = [
        RemovalTarget::SourceVersion(version),
        RemovalTarget::ClaimRevision(first),
    ];
    add(&test, &made_from(1, contents));
    for target in contents {
        remove(&test, target);
        assert_removed(&test, 1);
    }
}

#[test]
fn a_rendering_goes_with_the_output_it_was_made_from() {
    let (test, version) = seeded();
    let (_, second) = two_revisions(&test, version, 100);
    let source = RemovalTarget::SourceVersion(version);
    add(&test, &made_from(1, [source]));
    add(&test, &made_from(2, []));
    for (n, record) in [(11, Some(1)), (12, Some(2)), (13, None)] {
        add_rendering(&test, n, second, record);
    }
    remove(&test, source);
    let left: Vec<Uuid> = test
        .read(|db| wiki_repo::renderings(db, second))
        .unwrap()
        .into_iter()
        .map(|rendering| rendering.id)
        .collect();
    assert_eq!(left, [uuid(12), uuid(13)]);
}

#[test]
fn a_rendering_of_something_removed_meanwhile_is_not_stored() {
    let (test, version) = seeded();
    let (first, second) = two_revisions(&test, version, 100);
    let source = RemovalTarget::SourceVersion(version);
    add(&test, &made_from(1, [source]));
    remove(&test, source);
    remove(&test, RemovalTarget::ClaimRevision(first));
    for (revision, record, removed) in [
        (second, Some(1), "model record"),
        (first, None, "claim revision"),
    ] {
        let refused = try_rendering(&test, 11, revision, record);
        assert!(
            matches!(refused, Err(StoreError::Removed { what, .. }) if what == removed),
            "{refused:?}"
        );
    }
    assert_eq!(test.rows("rendering"), 0);
}

#[test]
fn an_output_made_from_content_removed_meanwhile_is_not_stored() {
    let (test, version) = seeded();
    let source = RemovalTarget::SourceVersion(version);
    remove(&test, source);
    let refused = test.write(|tx| add_model_record(tx, &made_from(1, [source])));
    assert!(
        matches!(refused, Err(StoreError::Removed { .. })),
        "{refused:?}"
    );
    assert_eq!(test.rows("model_record"), 0);
}

#[test]
fn a_removed_output_goes_on_the_other_device_too() {
    let (a, version) = seeded();
    let (_, second) = two_revisions(&a, version, 100);
    let source = RemovalTarget::SourceVersion(version);
    add(&a, &made_from(1, [source]));
    add_rendering(&a, 11, second, Some(1));
    let b = replica("output-b");
    sync(&a, &b);
    assert_eq!(output(&b, 1), "Ausgabe 1");

    remove(&a, source);
    sync(&a, &b);

    assert_removed(&b, 1);
    assert_eq!(b.rows("rendering"), 0);
}

/// One device removes the version while the other, offline, gives it to a model.
#[test]
fn an_output_that_arrives_after_the_removal_is_removed_then() {
    let (a, version) = seeded();
    let (_, second) = two_revisions(&a, version, 100);
    let source = RemovalTarget::SourceVersion(version);
    let b = replica("late-output-b");
    sync(&a, &b);
    add(&b, &made_from(1, [source]));
    // An answer can be empty: it is marked all the same.
    let empty = ModelRecord {
        output: String::new(),
        ..made_from(2, [source])
    };
    add(&b, &empty);
    add_rendering(&b, 11, second, Some(1));
    remove(&a, source);

    sync(&b, &a);
    apply(&a);

    assert_removed(&a, 1);
    assert_removed(&a, 2);
    assert_eq!(a.rows("rendering"), 0);
    let reason: String = a.one(
        "SELECT reason FROM removed_content WHERE id = ?1",
        &[&uuid(1).to_string()],
    );
    assert_eq!(reason, "asked", "the reason of the removal it follows");

    // A rendering of it can arrive later still.
    add_rendering(&b, 12, second, Some(1));
    sync(&b, &a);
    apply(&a);
    assert_eq!(a.rows("rendering"), 0);
}

/// The explanation of a suggested disagreement repeats the output it is from.
#[test]
fn an_explanation_goes_with_its_output_and_also_when_it_arrives_later() {
    let (a, version) = seeded();
    two_revisions(&a, version, 100);
    two_revisions(&a, version, 101);
    let source = RemovalTarget::SourceVersion(version);
    add(&a, &made_from(1, [source]));
    let b = replica("late-explanation-b");
    sync(&a, &b);
    let explain = |test: &TestDb| {
        let claims = [claim_id(100), claim_id(101)];
        let found = Disagreement {
            id: DisagreementId::between(claims[0], claims[1]),
            claims,
            reason: Reason::Suggested {
                explanation: "Ausgabe 1".into(),
                record: Some(uuid(1)),
            },
            certainty: Certainty::Possible,
            detector: Detector::CandidateModel,
            detected_at: at(2_500_000),
            status: Status::Open,
        };
        test.write(|tx| add_disagreement(tx, &found)).unwrap();
    };
    let explanations = |test: &TestDb| -> Vec<String> {
        test.all("SELECT explanation FROM disagreement", &[], |row| {
            row.get(0)
        })
    };
    explain(&b);
    let changed = b.execute("UPDATE disagreement SET explanation = ''", &[]);
    assert!(changed.is_err(), "not without a removal");
    remove(&a, source);
    sync(&b, &a);
    assert_eq!(explanations(&a), ["Ausgabe 1"]);
    apply(&a);
    assert_eq!(explanations(&a), [""]);
    sync(&a, &b);
    assert_eq!(explanations(&b), [""]);
}

/// The claim an output became is named after the call.
#[test]
fn content_named_later_takes_the_output_along_and_a_removed_output_is_refused() {
    let (test, version) = seeded();
    let (first, _) = two_revisions(&test, version, 100);
    let source = RemovalTarget::SourceVersion(version);
    let revision = RemovalTarget::ClaimRevision(first);
    add(&test, &made_from(1, [source]));
    let name = |contents: &BTreeSet<RemovalTarget>| {
        test.write(|tx| add_model_record_inputs(tx, uuid(1), contents))
    };
    name(&[source, revision].into()).unwrap();
    name(&[revision].into()).unwrap();
    assert_eq!(test.rows("model_record_input"), 2);
    remove(&test, revision);
    assert_removed(&test, 1);
    let refused = name(&[revision].into());
    assert!(
        matches!(refused, Err(StoreError::Removed { .. })),
        "{refused:?}"
    );
}

/// A sync can bring the marker of a record before the content it was given.
#[test]
fn a_marked_output_goes_before_its_inputs_arrive() {
    let (test, version) = seeded();
    let (_, second) = two_revisions(&test, version, 100);
    for n in [1, 2] {
        add(&test, &made_from(n, []));
        add_rendering(&test, 10 + n, second, Some(n));
    }
    test.write(|tx| {
        tx.execute(
            "INSERT INTO removed_content (id, kind, removed_at, reason)
             SELECT ?1, 'model_record', at, 'asked' FROM model_record WHERE id = ?1",
            &[&uuid(1).to_string()],
        )?;
        Ok::<_, StoreError>(())
    })
    .unwrap();

    apply(&test);

    assert_removed(&test, 1);
    assert_eq!(output(&test, 2), "Ausgabe 2");
    assert_eq!(test.rows("rendering"), 1);
}

/// The markers of one record, or of one version, differ when each device had its own reason.
#[test]
fn removals_on_two_devices_with_different_reasons_still_sync() {
    let (a, version) = seeded();
    let (first, _) = two_revisions(&a, version, 100);
    let source = RemovalTarget::SourceVersion(version);
    let revision = RemovalTarget::ClaimRevision(first);
    add(&a, &made_from(1, [source, revision]));
    let b = replica("both-b");
    sync(&a, &b);

    remove_because(&a, source, "license");
    remove_because(&b, revision, "wrong");
    remove_because(&b, source, "private");
    sync(&a, &b);
    sync(&b, &a);

    let reasons = |test: &TestDb| -> Vec<(String, String)> {
        test.all(
            "SELECT id, reason FROM removed_content ORDER BY id",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    };
    assert_eq!(reasons(&a), reasons(&b));
    for test in [&a, &b] {
        assert_removed(test, 1);
    }
}

#[test]
fn a_removal_record_still_never_changes_locally() {
    let (test, version) = seeded();
    remove(&test, RemovalTarget::SourceVersion(version));
    let error = test
        .execute("UPDATE removed_content SET reason = 'other'", &[])
        .unwrap_err();
    assert!(error.to_string().contains("append-only"), "{error}");
}

#[test]
fn a_removal_target_names_its_kind_and_id() {
    let id = uuid(7);
    for (target, kind) in [
        (
            RemovalTarget::SourceVersion(SourceVersionId::from_uuid(id)),
            RemovedKind::SourceVersion,
        ),
        (RemovalTarget::ClaimRevision(id), RemovedKind::ClaimRevision),
        (
            RemovalTarget::PageVersion(PageVersionId::from_uuid(id)),
            RemovedKind::PageVersion,
        ),
    ] {
        assert_eq!((target.kind(), target.id()), (kind, id));
    }
}
