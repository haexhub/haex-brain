use std::path::Path;

use super::*;
use crate::error::USAGE;
use crate::test_support::TempDir;

fn global(data: Option<&Path>, config: Option<&Path>) -> Global {
    Global {
        data: data.map(Path::to_owned),
        config: config.map(Path::to_owned),
        json: false,
    }
}

#[test]
fn a_new_data_directory_gets_a_database_and_a_device_but_no_full_copy_directory() {
    let root = TempDir::new("host-new");
    let data = root.path().join("daten");
    let host = Host::open(&global(Some(&data), None)).unwrap();
    assert!(data.join(DATABASE_FILE).is_file());
    assert!(data.join(device::DEVICE_FILE).is_file());
    assert!(!data.join(BLOB_DIR).exists());
    let registered: i64 = host
        .conn
        .query_row(
            "SELECT COUNT(*) FROM known_devices WHERE vault_device_uuid = ?1",
            [&host.ports.device],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(registered, 1);
}

#[test]
fn opening_again_keeps_the_device_and_the_database() {
    let data = TempDir::new("host-again");
    let first = Host::open(&global(Some(data.path()), None)).unwrap();
    let device = first.ports.device.clone();
    drop(first);
    let second = Host::open(&global(Some(data.path()), None)).unwrap();
    assert_eq!(second.ports.device, device);
}

#[test]
fn the_data_directory_comes_from_the_config_unless_given() {
    let root = TempDir::new("host-config");
    let config = root.path().join("brain.toml");
    let from_config = root.path().join("aus-config");
    std::fs::write(
        &config,
        format!("data_dir = {:?}\n", from_config.to_str().unwrap()),
    )
    .unwrap();
    Host::open(&global(None, Some(&config))).unwrap();
    assert!(from_config.join(DATABASE_FILE).is_file());
    let given = root.path().join("gegeben");
    Host::open(&global(Some(&given), Some(&config))).unwrap();
    assert!(given.join(DATABASE_FILE).is_file());
}

#[test]
fn without_a_data_directory_or_with_a_missing_config_it_is_a_usage_error() {
    let root = TempDir::new("host-usage");
    assert_eq!(Host::open(&global(None, None)).err().unwrap().code, USAGE);
    let missing = root.path().join("fehlt.toml");
    let error = Host::open(&global(Some(root.path()), Some(&missing)))
        .err()
        .unwrap();
    assert_eq!(error.code, USAGE);
    assert!(!root.path().join(DATABASE_FILE).exists());
}
