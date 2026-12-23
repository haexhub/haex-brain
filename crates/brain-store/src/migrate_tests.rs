use rusqlite::Connection;

use super::*;

fn connection() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn
}

fn tables(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap();
    stmt.query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn has_table(conn: &Connection, name: &str) -> bool {
    tables(conn).iter().any(|t| t == name)
}

// ---- file selection ----

#[test]
fn only_numbered_sql_files_are_selected_and_they_come_sorted() {
    let files = [
        ("0002_sources.sql", "B"),
        ("notes.sql", "not numbered"),
        ("0000_base.sql", "A"),
        ("README.md", "doc"),
        ("1_short.sql", "x"),
        ("00001_long.sql", "x"),
        ("0003.sql", "x"),
        ("0004_note.sql.bak", "x"),
        ("00a4_letters.sql", "x"),
    ];
    let selected = select_numbered(&files).unwrap();
    let versions: Vec<u32> = selected.iter().map(|m| m.version).collect();
    assert_eq!(versions, vec![0, 2]);
    assert_eq!(selected[0].name, "0000_base.sql");
    assert_eq!(selected[0].sql, "A");
}

#[test]
fn two_files_with_one_number_are_refused() {
    let files = [("0001_a.sql", "x"), ("0001_b.sql", "y")];
    assert!(matches!(
        select_numbered(&files),
        Err(MigrateError::DuplicateNumber { version: 1 })
    ));
}

// ---- shipped schema ----

#[test]
fn shipped_migrations_are_the_numbered_files() {
    let shipped = shared_migrations().unwrap();
    assert!(!shipped.is_empty());
    assert_eq!(shipped[0].name, "0000_base.sql");
    assert!(shipped
        .windows(2)
        .all(|pair| pair[0].version < pair[1].version));
}

/// A connection with the tests' `known_devices` table and every shipped migration, applied with
/// foreign keys off as haex-crdt does.
fn migrated_connection() -> Connection {
    let conn = connection();
    conn.execute_batch(include_str!("../tests/common/known_devices.sql"))
        .unwrap();
    conn.pragma_update(None, "foreign_keys", false).unwrap();
    for migration in shared_migrations().unwrap() {
        conn.execute_batch(migration.sql).unwrap();
    }
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn
}

#[test]
fn every_numbered_file_applies_to_a_fresh_connection_with_known_devices_present() {
    let conn = migrated_connection();
    for table in ["known_devices", "removed_content", "removed_content_blob"] {
        assert!(has_table(&conn, table), "{table}");
    }
    let violations: i64 = conn
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(violations, 0);
}

#[test]
fn removed_content_keeps_hashes_never_file_contents() {
    let conn = migrated_connection();
    let hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    // A hash mapping needs its removal record.
    let orphan = conn.execute(
        "INSERT INTO removed_content_blob (id, removed_content_id, sha256)
         VALUES ('b0', 'missing', ?1)",
        [hash],
    );
    assert!(orphan.is_err());

    conn.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason) VALUES ('r1', 'source_version', '2026-12-12T00:00:00Z', 'license')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO removed_content_blob (id, removed_content_id, sha256) VALUES ('b1', 'r1', ?1)",
        [hash],
    )
    .unwrap();

    // The mapping holds a hash and nothing else; a malformed hash is refused.
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('removed_content_blob') ORDER BY cid")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(columns, vec!["id", "removed_content_id", "sha256"]);
    for malformed in ["not-a-hash", &hash.to_uppercase()] {
        let result = conn.execute(
            "INSERT INTO removed_content_blob (id, removed_content_id, sha256) VALUES ('b2', 'r1', ?1)",
            [malformed],
        );
        assert!(result.is_err(), "{malformed}");
    }
}

// ---- device-local conventions (T047) ----

const HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const REGISTERED: &str = "0b6c1a52-3f1e-4d34-9d3a-6c1b7e3c9a10";
const UNREGISTERED: &str = "9d9d9d9d-0000-4000-8000-000000000000";

fn insert_location(conn: &Connection, device: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO blob_location_no_sync (sha256, vault_device_uuid, path_under_brain_folder, present)
         VALUES (?1, ?2, 'e3/b0/e3b0c442', 1)",
        (HASH, device),
    )
}

#[test]
fn a_blob_location_write_succeeds_for_the_registered_device_and_is_rejected_for_another() {
    let conn = migrated_connection();
    conn.execute(
        "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
        [REGISTERED],
    )
    .unwrap();
    conn.execute("INSERT INTO blob (sha256, size) VALUES (?1, 0)", [HASH])
        .unwrap();

    insert_location(&conn, REGISTERED).unwrap();
    let error = insert_location(&conn, UNREGISTERED).unwrap_err();
    assert!(error.to_string().contains("FOREIGN KEY"), "{error}");
}

fn foreign_key_targets(conn: &Connection, table: &str) -> Vec<(String, String)> {
    conn.prepare("SELECT \"table\", \"from\" FROM pragma_foreign_key_list(?1)")
        .unwrap()
        .query_map([table], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn device_local_tables_reference_known_devices_and_synchronised_tables_never_reference_them() {
    let conn = migrated_connection();
    let mut checked_local = 0;
    for table in tables(&conn) {
        let virtual_table: bool = conn
            .query_row(
                "SELECT sql LIKE 'CREATE VIRTUAL%' FROM sqlite_master WHERE name = ?1",
                [&table],
                |row| row.get(0),
            )
            .unwrap();
        let targets = foreign_key_targets(&conn, &table);
        if table.ends_with("_no_sync") && !virtual_table {
            checked_local += 1;
            assert!(
                targets
                    .iter()
                    .any(|(target, column)| target == "known_devices"
                        && column == "vault_device_uuid"),
                "{table} needs a foreign key from vault_device_uuid to known_devices"
            );
        } else {
            assert!(
                targets
                    .iter()
                    .all(|(target, _)| !target.ends_with("_no_sync")),
                "{table} is synchronised and must not reference a device-local table"
            );
        }
    }
    assert!(checked_local >= 1, "blob_location_no_sync is device-local");
}

#[test]
fn the_archive_location_report_is_synchronised() {
    let conn = migrated_connection();
    assert!(has_table(&conn, "archive_location_report"));
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('archive_location_report') ORDER BY cid")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        columns,
        vec!["id", "sha256", "vault_device_uuid", "present", "checked_at"]
    );
}

#[test]
fn the_first_numbered_files_are_base_wiki_and_sources() {
    let names: Vec<&str> = shared_migrations()
        .unwrap()
        .iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(
        &names[..3],
        ["0000_base.sql", "0001_wiki.sql", "0002_sources.sql"]
    );
}

#[test]
fn the_evidence_tables_are_shipped_synchronised_and_versions_hold_no_content() {
    let conn = migrated_connection();
    for table in [
        "source_extraction",
        "full_copy",
        "full_copy_extraction",
        "quote_check",
    ] {
        assert!(has_table(&conn, table), "{table}");
    }
    for (table, gone) in [
        ("source_version", "original_blob"),
        ("source_version", "text_blob"),
        ("source_version", "extractor_version"),
        ("quote", "source_version_id"),
    ] {
        let present: bool = conn
            .query_row(
                "SELECT count(*) > 0 FROM pragma_table_info(?1) WHERE name = ?2",
                [table, gone],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!present, "{table}.{gone}");
    }
    let triggers: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND name IN (
                 'source_extraction_append_only', 'source_extraction_removal_only',
                 'full_copy_append_only', 'full_copy_removal_only',
                 'full_copy_extraction_append_only', 'full_copy_extraction_removal_only',
                 'full_copy_removal_records_hashes', 'full_copy_extraction_removal_records_hashes',
                 'quote_check_append_only', 'quote_check_removal_only')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(triggers, 10);
}
