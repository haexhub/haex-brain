//! Shared setup for the store integration tests.

#![allow(dead_code)]

use brain_store::migrate;
use rusqlite::{Connection, ToSql};

/// The test's `known_devices` table, shared with the tests of brain-kb.
pub const KNOWN_DEVICES: &str = include_str!("known_devices.sql");

/// A device registered in `known_devices`.
pub const DEVICE: &str = "0b6c1a52-3f1e-4d34-9d3a-6c1b7e3c9a10";
/// A second registered device.
pub const OTHER_DEVICE: &str = "5f0e0c8a-9a52-4a0e-8c2f-0a5d9d5f7b11";
/// A device that is not registered.
pub const UNKNOWN_DEVICE: &str = "9d9d9d9d-0000-4000-8000-000000000000";

/// A fresh connection with `known_devices`, every shipped migration, and two registered devices.
pub fn db() -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn.execute_batch(KNOWN_DEVICES).unwrap();
    migrate::migrate(&mut conn, &migrate::shared_migrations().unwrap()).unwrap();
    for device in [DEVICE, OTHER_DEVICE] {
        conn.execute(
            "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
            [device],
        )
        .unwrap();
    }
    conn
}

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
pub mod fixtures;
pub mod synced_rows;
