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

/// Runs every shipped migration on `conn`, in number order and without a ledger. Foreign keys are
/// off meanwhile, as haex-crdt keeps them: a table rebuild drops tables others refer to.
pub fn apply_shared_migrations(conn: &Connection) {
    let foreign_keys: bool = conn
        .pragma_query_value(None, "foreign_keys", |row| row.get(0))
        .unwrap();
    conn.pragma_update(None, "foreign_keys", false).unwrap();
    for migration in migrate::shared_migrations().unwrap() {
        conn.execute_batch(migration.sql).unwrap();
    }
    conn.pragma_update(None, "foreign_keys", foreign_keys)
        .unwrap();
}

/// A plain in-memory connection with `known_devices`, haex-crdt's settings table, every shipped
/// migration, and two registered devices, for the schema tests, which run raw SQL against the shared migrations; brain's own
/// functions run on [`test_db`].
pub fn plain_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn.execute_batch(KNOWN_DEVICES).unwrap();
    conn.execute_batch(crdt::CONFIGS).unwrap();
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

/// A haex-crdt database with two registered devices.
pub fn test_db() -> TestDb {
    TestDb::with_devices("store", &[DEVICE, OTHER_DEVICE])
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
pub mod opinions;
pub mod page_versions;
pub mod replicas;
pub mod synced_rows;
