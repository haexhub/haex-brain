//! Shared setup for the store integration tests.

#![allow(dead_code)]

use brain_store::migrate;
use rusqlite::{Connection, ToSql};

pub use crdt_db::{TestDb, KNOWN_DEVICES};

/// A device registered in `known_devices`.
pub const DEVICE: &str = "0b6c1a52-3f1e-4d34-9d3a-6c1b7e3c9a10";
/// A second registered device.
pub const OTHER_DEVICE: &str = "5f0e0c8a-9a52-4a0e-8c2f-0a5d9d5f7b11";
/// A device that is not registered.
pub const UNKNOWN_DEVICE: &str = "9d9d9d9d-0000-4000-8000-000000000000";

/// Runs every shipped migration on `conn`, in number order and without a ledger.
pub fn apply_shared_migrations(conn: &Connection) {
    for migration in migrate::shared_migrations().unwrap() {
        conn.execute_batch(migration.sql).unwrap();
    }
}

/// A fresh connection with `known_devices`, every shipped migration, and two registered devices.
pub fn db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn.execute_batch(KNOWN_DEVICES).unwrap();
    apply_shared_migrations(&conn);
    register_devices(&conn);
    conn
}

fn register_devices(conn: &Connection) {
    for device in [DEVICE, OTHER_DEVICE] {
        conn.execute(
            "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
            [device],
        )
        .unwrap();
    }
}

/// A haex-crdt database with two registered devices, and a plain connection to it for the
/// writers, which take a `Connection` until research R17's pull request 3; the readers under test
/// read through the database with [`read_both!`].
pub fn crdt_db(name: &str) -> (TestDb, Connection) {
    let test = TestDb::new(name);
    let conn = test.plain();
    register_devices(&conn);
    (test, conn)
}

/// Runs a reader on haex-crdt's read view and again inside a write transaction, checks that both
/// read the same, and returns what the read view read.
#[allow(unused_macros)]
macro_rules! read_both {
    ($test:expr, |$db:ident| $reader:expr) => {{
        let view = brain_store::db::Transactions::read(&$test.db, |$db| {
            Ok::<_, brain_store::StoreError>($reader)
        })
        .unwrap();
        let in_write = brain_store::db::Transactions::write(&$test.db, |$db| {
            Ok::<_, brain_store::StoreError>($reader)
        })
        .unwrap();
        assert_eq!(
            format!("{view:?}"),
            format!("{in_write:?}"),
            "the read view and a write read alike"
        );
        view
    }};
}
#[allow(unused_imports)]
pub(crate) use read_both;

pub fn count(conn: &Connection, sql: &str, params: &[&dyn ToSql]) -> i64 {
    conn.query_row(sql, params, |row| row.get(0)).unwrap()
}

pub fn rows(conn: &Connection, table: &str) -> i64 {
    count(conn, &format!("SELECT count(*) FROM {table}"), &[])
}

/// The message of the error a statement fails with.
pub fn failure(conn: &Connection, sql: &str, params: &[&dyn ToSql]) -> String {
    conn.execute(sql, params)
        .expect_err("the statement must fail")
        .to_string()
}

pub mod crdt;
pub mod crdt_db;
pub mod fixtures;
pub mod synced_rows;
