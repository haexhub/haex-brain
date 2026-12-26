//! Storing model outputs with the identity of the model (T083, FR-043, FR-083).

mod common;

use std::collections::BTreeSet;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::BlobId;
use brain_core::model_identity::ModelIdentity;
use brain_store::db::Transactions;
use brain_store::model_repo::{add_model_record, model_record, ModelRecord};
use brain_store::StoreError;
use common::fixtures::{at, uuid};
use common::replicas::{replica, sync};
use common::{failure, plain_db, read_both, test_db, TestDb};
use serde_json::json;

fn record(n: u128, identity: ModelIdentity) -> ModelRecord {
    ModelRecord {
        id: uuid(n),
        actor: Actor::User,
        purpose: "read_structure".into(),
        identity,
        settings: json!({ "temperature": 0.2, "seed": 7 }),
        input_fingerprint: BlobId::of(b"input"),
        made_from: BTreeSet::new(),
        output: "{\"wert\": \"0,50 kg\"}\n".into(),
        at: at(2_000_000),
    }
}

fn qwen() -> ModelIdentity {
    ModelIdentity::new("qwen", "3-8b-q4", "sha256:aaaa", "sha256:bbbb").unwrap()
}

fn add(test: &TestDb, record: &ModelRecord) {
    test.write(|tx| add_model_record(tx, record)).unwrap();
}

#[test]
fn a_record_reads_back_with_every_actor_and_its_model() {
    let test = test_db();
    let actors = [
        Actor::User,
        Actor::Assistant {
            model_identity_id: qwen().id(),
        },
        Actor::agent("helfer", AccessLevel::ReadPropose).unwrap(),
    ];
    for (n, actor) in (1..).zip(actors) {
        let mut expected = record(n, qwen().with_adapter("physik", "2").unwrap());
        expected.actor = actor;
        add(&test, &expected);
        assert_eq!(
            read_both!(test, |db| model_record(db, uuid(n))).unwrap(),
            expected
        );
    }
    assert_eq!(test.rows("model_identity"), 1, "one row for one model");
    assert_eq!(test.rows("model_record"), 3);
}

#[test]
fn another_version_or_adapter_is_another_model() {
    let test = test_db();
    let newer = ModelIdentity::new("qwen", "3-8b-q5", "sha256:aaaa", "sha256:bbbb").unwrap();
    let tuned = qwen().with_adapter("physik", "2").unwrap();
    for (n, identity) in (1..).zip([qwen(), newer, tuned]) {
        add(&test, &record(n, identity.clone()));
        let stored = test.read(|db| model_record(db, uuid(n))).unwrap();
        assert_eq!(stored.identity, identity);
    }
    assert_eq!(test.rows("model_identity"), 3);
}

#[test]
fn an_unknown_record_is_not_found() {
    let test = test_db();
    let missing = test.read(|db| model_record(db, uuid(1)));
    assert!(matches!(
        missing,
        Err(StoreError::NotFound {
            what: "model record",
            ..
        })
    ));
}

#[test]
fn records_of_the_same_model_on_two_devices_merge() {
    let (a, b) = (replica("model-a"), replica("model-b"));
    add(&a, &record(1, qwen()));
    add(&b, &record(2, qwen()));
    sync(&a, &b);
    sync(&b, &a);
    for test in [&a, &b] {
        assert_eq!(test.rows("model_identity"), 1);
        for n in [1, 2] {
            let stored = test.read(|db| model_record(db, uuid(n))).unwrap();
            assert_eq!(stored, record(n, qwen()));
        }
    }
}

#[test]
fn the_schema_changes_and_deletes_nothing() {
    let conn = plain_db();
    assert!(common::synced_rows::insert_all(&conn, &[]).is_empty());
    for (sql, reason) in [
        ("UPDATE model_record SET output = 'y'", "append-only"),
        ("UPDATE model_record SET output = ''", "append-only"),
        ("DELETE FROM model_record", "no routine deletion"),
        (
            "UPDATE model_record_input SET content_id = 'y'",
            "append-only",
        ),
        ("DELETE FROM model_record_input", "no routine deletion"),
        ("UPDATE model_identity SET version = '4'", "append-only"),
        ("DELETE FROM model_identity", "no routine deletion"),
    ] {
        let message = failure(&conn, sql, &[]);
        assert!(message.contains(reason), "{sql}: {message}");
    }
}
