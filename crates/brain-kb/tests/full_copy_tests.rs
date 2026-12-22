//! A full copy on request (T063j, FR-096, FR-090): only the user asks for one; the source is
//! fetched again and the copy belongs to the existing version when the bytes are equal, or to
//! the new version, which is reported together with the earlier version that could not get one.
//! An unreachable source gets no copy and the result says why.

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::error::PortError;
use brain_core::ids::{BlobId, ModelIdentityId, SourceId};
use brain_core::ports::{BlobPort, FetchMetadata, Fetched};
use brain_kb::full_copy::{add_source_keeping_full_copy, keep_full_copy, FullCopyOutcome};
use brain_kb::sources::{add_source, RepositoryFile, SourceRequest};
use brain_kb::KbError;
use brain_sources::archive::SourcesError;
use brain_store::archive_report::{location_of, ArchiveLocation};
use brain_store::db::Transactions;
use brain_store::source_repo::{self, SourceType};
use common::*;
use uuid::Uuid;

const CHANGED: &str = "Vorwort.\n\nAnders.";

/// The pendulum text added as a source without a full copy.
fn known_source(test: &TestDb, world: &World) -> SourceId {
    add_source(test, &world.env(), &Actor::User, &text_source(LOCATOR))
        .unwrap()
        .source
        .id
}

fn held_here_and_reported(test: &TestDb, world: &World, hash: &BlobId) -> bool {
    let held = test
        .read(|db| source_repo::blob_location(db, DEVICE, hash))
        .unwrap()
        .is_some_and(|location| location.present);
    let reported = matches!(
        test.read(|db| location_of(db, hash, &world.settings, &world.clock)).unwrap(),
        ArchiveLocation::Known { holders } if holders.iter().any(|h| h.device == DEVICE)
    );
    held && reported
}

#[test]
fn equal_bytes_attach_the_copy_to_the_existing_version() {
    let (test, world) = (test_db(), World::new());
    let source = known_source(&test, &world);
    let version = test
        .read(|db| source_repo::versions_of(db, source))
        .unwrap()[0]
        .id;
    let result = keep_full_copy(&test, &world.env(), &Actor::User, source).unwrap();
    let original = BlobId::of(SOURCE_TEXT.as_bytes());
    assert_eq!(
        result.outcome,
        FullCopyOutcome::Kept {
            version,
            original: original.clone()
        }
    );
    assert!(result.source.keep_full_copy);
    assert_eq!(count(&test, "SELECT count(*) FROM source_version"), 1);
    assert_eq!(
        test.read(|db| source_repo::full_copy(db, version))
            .unwrap()
            .unwrap()
            .original,
        original
    );
    assert_eq!(world.blobs.len(), 1, "the text equals the original bytes");
    assert!(held_here_and_reported(&test, &world, &original));
}

#[test]
fn changed_bytes_give_the_copy_to_the_new_version_and_name_the_earlier_one() {
    let (test, world) = (test_db(), World::new());
    let source = known_source(&test, &world);
    let earlier = test
        .read(|db| source_repo::versions_of(db, source))
        .unwrap()[0]
        .id;
    world.advance_days(1);
    world.serve(LOCATOR, CHANGED);
    let result = keep_full_copy(&test, &world.env(), &Actor::User, source).unwrap();
    let FullCopyOutcome::KeptForNewVersion {
        version,
        original,
        earlier: reported,
    } = result.outcome
    else {
        panic!("expected a new version, got {:?}", result.outcome);
    };
    assert_eq!(reported, earlier);
    assert_ne!(version, earlier);
    assert_eq!(original, BlobId::of(CHANGED.as_bytes()));
    assert!(test
        .read(|db| source_repo::full_copy(db, earlier))
        .unwrap()
        .is_none());
    assert!(test
        .read(|db| source_repo::full_copy(db, version))
        .unwrap()
        .is_some());
    assert!(world.blobs.exists(&original).unwrap());
    let again = keep_full_copy(&test, &world.env(), &Actor::User, source).unwrap();
    assert_eq!(again.outcome, FullCopyOutcome::Kept { version, original });
}

#[test]
fn an_unreachable_source_gets_no_copy_and_the_reason_is_given() {
    let (test, world) = (test_db(), World::new());
    let source = known_source(&test, &world);
    world.fetch.fail(
        LOCATOR,
        PortError::NotFound {
            port: "FetchPort",
            what: LOCATOR.into(),
        },
    );
    let result = keep_full_copy(&test, &world.env(), &Actor::User, source).unwrap();
    match &result.outcome {
        FullCopyOutcome::NotMade { reason } => assert!(reason.contains(LOCATOR), "{reason}"),
        other => panic!("expected no copy, got {other:?}"),
    }
    assert!(!result.source.keep_full_copy, "the request is not kept");
    assert_eq!(count(&test, "SELECT count(*) FROM full_copy"), 0);
    assert_eq!(world.blobs.writes(), 0);
}

#[test]
fn a_source_that_is_not_permitted_is_refused_and_left_as_it_was() {
    let (test, world) = (test_db(), World::new());
    let source = known_source(&test, &world);
    let nothing = brain_core::ports_fakes::FakePermit::new();
    let env = brain_kb::Env {
        permit: &nothing,
        ..world.env()
    };
    let error = keep_full_copy(&test, &env, &Actor::User, source).unwrap_err();
    assert!(
        matches!(
            error,
            KbError::Sources(SourcesError::Port(PortError::NotPermitted { .. }))
        ),
        "{error:?}"
    );
    assert!(
        !test
            .read(|db| source_repo::source(db, source))
            .unwrap()
            .keep_full_copy
    );
}

#[test]
fn only_the_user_may_ask_for_a_full_copy() {
    let (test, world) = (test_db(), World::new());
    let source = known_source(&test, &world);
    let fetches = world.fetch.calls().len();
    let assistant = Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(1)),
    };
    let agent = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    for actor in [agent, assistant] {
        let error = keep_full_copy(&test, &world.env(), &actor, source).unwrap_err();
        assert!(matches!(error, KbError::NotAllowed { .. }), "{error:?}");
        let error = add_source_keeping_full_copy(
            &test,
            &world.env(),
            &actor,
            &text_source("notes/neu.txt"),
        )
        .unwrap_err();
        assert!(matches!(error, KbError::NotAllowed { .. }), "{error:?}");
    }
    assert_eq!(world.fetch.calls().len(), fetches, "nothing fetched");
    assert!(
        !test
            .read(|db| source_repo::source(db, source))
            .unwrap()
            .keep_full_copy
    );
}

#[test]
fn a_new_source_added_with_the_option_keeps_its_first_version() {
    let (test, world) = (test_db(), World::new());
    let result =
        add_source_keeping_full_copy(&test, &world.env(), &Actor::User, &text_source(LOCATOR))
            .unwrap();
    assert!(result.source.keep_full_copy);
    let FullCopyOutcome::Kept { version, original } = result.outcome else {
        panic!("expected a kept copy, got {:?}", result.outcome);
    };
    assert_eq!(result.fetched.unwrap().version.id, version);
    assert_eq!(original, BlobId::of(SOURCE_TEXT.as_bytes()));
    assert_eq!(world.blobs.get(&original).unwrap(), SOURCE_TEXT.as_bytes());
    assert!(held_here_and_reported(&test, &world, &original));
}

#[test]
fn a_web_page_keeps_its_html_and_its_text_and_this_device_reports_both() {
    let (test, world) = (test_db(), World::new());
    let page = "https://example.org/pendel";
    let html = "<html><body><p>Ein Pendel schwingt.</p></body></html>";
    world.permit.allow(page);
    world.fetch.respond(
        page,
        Fetched {
            bytes: html.as_bytes().to_vec(),
            metadata: FetchMetadata {
                retrieved_from: page.to_owned(),
                content_type: Some("text/html".into()),
                revision: None,
            },
        },
    );
    let request = SourceRequest {
        locator: page.to_owned(),
        ty: SourceType::Web,
        file: None,
    };
    let result = add_source_keeping_full_copy(&test, &world.env(), &Actor::User, &request).unwrap();
    let FullCopyOutcome::Kept { version, original } = result.outcome else {
        panic!("expected a kept copy, got {:?}", result.outcome);
    };
    let copy = test
        .read(|db| source_repo::full_copy(db, version))
        .unwrap()
        .unwrap();
    assert_eq!(world.blobs.len(), 2);
    assert_eq!(copy.texts.len(), 1);
    assert!(held_here_and_reported(&test, &world, &original));
    assert!(held_here_and_reported(&test, &world, &copy.texts[0].1));
}

#[test]
fn a_repository_source_has_no_full_copy() {
    let (test, world) = (test_db(), World::new());
    let request = SourceRequest {
        locator: "https://example.org/physik.git".to_owned(),
        ty: SourceType::Repository,
        file: Some(RepositoryFile {
            revision: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            path: brain_core::ids::RepositoryPath::parse("a.txt").unwrap(),
        }),
    };
    let error =
        add_source_keeping_full_copy(&test, &world.env(), &Actor::User, &request).unwrap_err();
    assert!(matches!(error, KbError::Invalid(_)), "{error:?}");
    assert!(world.fetch.calls().is_empty());
}
