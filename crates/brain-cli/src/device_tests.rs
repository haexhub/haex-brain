use std::fs;

use brain_store::migrate;
use rusqlite::Connection;

use super::*;
use crate::test_support::TempDir;

fn stub_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    migrate::apply_cli_known_devices(&conn).unwrap();
    conn
}

fn registered(conn: &Connection, device: &str) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM known_devices WHERE vault_device_uuid = ?1",
        [device],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_new_data_directory_gets_a_device_id_that_is_written_down() {
    let dir = TempDir::new("device-new");
    let id = device_id(dir.path()).unwrap();
    let written = fs::read_to_string(dir.path().join(DEVICE_FILE)).unwrap();
    assert_eq!(written.trim(), id.to_string());
    assert_eq!(id.get_version_num(), 4);
}

#[test]
fn the_device_id_stays_the_same_across_runs() {
    let dir = TempDir::new("device-same");
    let first = device_id(dir.path()).unwrap();
    let second = device_id(dir.path()).unwrap();
    assert_eq!(first, second);
}

#[test]
fn two_data_directories_are_two_devices() {
    let (a, b) = (TempDir::new("device-a"), TempDir::new("device-b"));
    assert_ne!(device_id(a.path()).unwrap(), device_id(b.path()).unwrap());
}

#[test]
fn a_damaged_device_file_is_an_error_and_is_not_replaced() {
    let dir = TempDir::new("device-damaged");
    fs::write(dir.path().join(DEVICE_FILE), "not a uuid\n").unwrap();
    let error = device_id(dir.path()).unwrap_err();
    assert!(matches!(error, DeviceError::Damaged { .. }), "{error:?}");
    let kept = fs::read_to_string(dir.path().join(DEVICE_FILE)).unwrap();
    assert_eq!(kept, "not a uuid\n");
}

#[test]
fn the_device_is_registered_once_in_known_devices() {
    let conn = stub_db();
    let id = Uuid::new_v4();
    register(&conn, id).unwrap();
    register(&conn, id).unwrap();
    assert_eq!(registered(&conn, &id.to_string()), 1);
}

#[test]
fn a_device_scoped_write_succeeds_only_after_registration() {
    let mut conn = stub_db();
    migrate::migrate(&mut conn, &migrate::shared_migrations().unwrap()).unwrap();
    let id = Uuid::new_v4();
    assert!(brain_store::fts::rebuild(&mut conn, &id.to_string()).is_err());
    register(&conn, id).unwrap();
    assert_eq!(
        brain_store::fts::rebuild(&mut conn, &id.to_string()).unwrap(),
        0
    );
}
