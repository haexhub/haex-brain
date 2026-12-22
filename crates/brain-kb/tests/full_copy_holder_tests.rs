//! Full copies held on other devices (T058, FR-011, FR-093): `where_from` names the last confirmed
//! holder while its report is fresh, and the holding device says it holds the copy.

mod common;

use brain_core::actor::Actor;
use brain_kb::read::where_from;
use brain_store::db::Transactions;
use common::*;

/// Records a full copy of the claim's version that only `OTHER_DEVICE` holds, reported now.
fn full_copy_on_other_device(
    test: &TestDb,
    world: &World,
    claim: brain_core::ids::ClaimId,
) -> brain_core::ids::BlobId {
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let origin = only_origin(&view);
    let hash = origin.version.archive_hash.clone();
    test.write(|tx| {
        brain_store::source_repo::set_keep_full_copy(tx, origin.source.id, true)?;
        brain_store::source_repo::add_full_copy(
            tx,
            &brain_store::source_repo::NewFullCopy {
                source_version: origin.version.id,
                original: &brain_store::source_repo::StoredBlob {
                    hash: hash.clone(),
                    size: SOURCE_TEXT.len() as u64,
                },
                texts: &[],
                requested_at: world.clock_now(),
                made_on_device: OTHER_DEVICE,
            },
        )?;
        brain_store::archive_report::file_added(tx, OTHER_DEVICE, &hash, "copy", &world.clock)
    })
    .unwrap();
    hash
}

#[test]
fn a_device_without_the_full_copy_shows_the_last_confirmed_holder_while_the_report_is_fresh() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    let hash = full_copy_on_other_device(&test, &world, claim);
    world.advance_days(29);
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let copy = only_origin(&view).full_copy.clone().expect("a full copy");
    assert_eq!(copy.hash, hash);
    assert!(!copy.held_here);
    match copy.location {
        brain_store::archive_report::ArchiveLocation::Known { holders } => {
            assert_eq!(holders.len(), 1);
            assert_eq!(holders[0].device, OTHER_DEVICE);
            assert_eq!(holders[0].checked_at.unix_seconds(), START);
        }
        other => panic!("expected a known holder, got {other:?}"),
    }
}

#[test]
fn an_old_report_leaves_the_location_unknown_with_its_last_confirmation() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    full_copy_on_other_device(&test, &world, claim);
    world.advance_days(30);
    let view = test
        .read(|db| where_from(db, &world.env(), &Actor::User, claim))
        .unwrap();
    let copy = only_origin(&view).full_copy.clone().expect("a full copy");
    assert_eq!(
        copy.location,
        brain_store::archive_report::ArchiveLocation::Unknown {
            last_checked: Some(brain_core::ports::Timestamp::from_unix_seconds(START))
        }
    );
}

#[test]
fn the_device_holding_the_full_copy_says_so() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    full_copy_on_other_device(&test, &world, claim);
    let view = test
        .read(|db| where_from(db, &world.env_on(OTHER_DEVICE), &Actor::User, claim))
        .unwrap();
    let origin = only_origin(&view);
    assert!(origin.full_copy.as_ref().unwrap().held_here);
    assert!(!origin.verified_here, "holding a copy is no verification");
}
