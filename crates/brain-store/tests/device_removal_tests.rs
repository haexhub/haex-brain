//! A device that leaves `known_devices` takes its device-scoped rows along (T141h, haex-vault
//! ADR-0018 and ADR-0001): every foreign key to `known_devices` cascades on delete.

mod common;

use common::{count, rows, DEVICE, OTHER_DEVICE};
use rusqlite::Connection;

const HASH: &str = "abababababababababababababababababababababababababababababababab";

fn foreign_keys_to_known_devices(conn: &Connection) -> Vec<(String, String)> {
    conn.prepare(
        "SELECT m.name, f.on_delete FROM sqlite_master m
         JOIN pragma_foreign_key_list(m.name) f
         WHERE m.type = 'table' AND f.\"table\" = 'known_devices' ORDER BY m.name",
    )
    .unwrap()
    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

#[test]
fn every_foreign_key_to_known_devices_cascades_on_delete() {
    let found = foreign_keys_to_known_devices(&common::plain_db());
    let tables: Vec<&str> = found.iter().map(|(table, _)| table.as_str()).collect();
    assert_eq!(tables, ["archive_location_report", "blob_location_no_sync"]);
    for (table, on_delete) in &found {
        assert_eq!(on_delete, "CASCADE", "{table}");
    }
}

#[test]
fn deleting_a_device_removes_its_rows_and_keeps_those_of_other_devices() {
    let conn = common::plain_db();
    conn.execute("INSERT INTO blob (sha256, size) VALUES (?1, 1)", [HASH])
        .unwrap();
    for device in [DEVICE, OTHER_DEVICE] {
        conn.execute(
            "INSERT INTO blob_location_no_sync
                 (sha256, vault_device_uuid, path_under_brain_folder, present)
             VALUES (?1, ?2, 'blobs/ab', 1)",
            [HASH, device],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO archive_location_report (id, sha256, vault_device_uuid, present, checked_at)
             VALUES (?1 || ?2, ?1, ?2, 1, 't')",
            [HASH, device],
        )
        .unwrap();
    }

    conn.execute(
        "DELETE FROM known_devices WHERE vault_device_uuid = ?1",
        [DEVICE],
    )
    .unwrap();

    for table in ["blob_location_no_sync", "archive_location_report"] {
        let left = |device: &str| {
            count(
                &conn,
                &format!("SELECT count(*) FROM {table} WHERE vault_device_uuid = ?1"),
                &[&device],
            )
        };
        assert_eq!(left(DEVICE), 0, "{table}: the removed device's row went");
        assert_eq!(
            left(OTHER_DEVICE),
            1,
            "{table}: the other device's row stays"
        );
    }
    assert_eq!(rows(&conn, "blob"), 1, "the blob row outlives every holder");
}
