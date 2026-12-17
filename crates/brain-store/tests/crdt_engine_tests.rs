//! The shared migrations under haex-crdt itself (T141l), as haex-vault applies them: its migration
//! engine runs them after a `known_devices` table, one statement per breakpoint, through its
//! parser, and every open installs its triggers only on synchronised tables keyed by one `NOT NULL`
//! column that is no foreign key. A row then lands in every synchronised table under those
//! triggers.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use brain_store::migrate;
use common::synced_rows::{self, ROWS};
use haex_crdt::{
    Database, DatabaseConfig, MigrationName, SqlCipherKey, StaticDeviceId, StaticMigrationSource,
    TestSigner, DEFAULT_TRIGGER_VERSION,
};
use uuid::Uuid;

/// The vault creates `known_devices` in a migration of its own that sorts before every brain
/// migration; the CLI stub stands in for it.
const KNOWN_DEVICES: &str = include_str!("../schema/cli_known_devices.sql");

/// A scratch directory removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "brain-store-crdt-{name}-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `known_devices` first, then the brain's migrations under the names the vault gives them.
fn migration_source() -> Arc<StaticMigrationSource> {
    let mut migrations = BTreeMap::new();
    migrations.insert(
        MigrationName::from("0002_known_devices"),
        KNOWN_DEVICES.to_owned(),
    );
    for migration in migrate::shared_migrations().unwrap() {
        let stem = migration.name.trim_end_matches(".sql");
        migrations.insert(
            MigrationName::from(format!("brain_{stem}")),
            migration.sql.to_owned(),
        );
    }
    Arc::new(StaticMigrationSource(migrations))
}

fn open(dir: &Path) -> Database {
    Database::open(DatabaseConfig {
        path: dir.join("vault.db"),
        key: SqlCipherKey::new("brain-crdt-engine-test"),
        create_if_missing: true,
        bootstrap: Arc::new(StaticDeviceId(Uuid::new_v4())),
        signature_provider: Arc::new(TestSigner::new("brain")),
        migration_source: migration_source(),
        trigger_version: DEFAULT_TRIGGER_VERSION,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
        hold_limits: haex_crdt::HoldLimits::default(),
        hold_policy: Arc::new(haex_crdt::NoHoldPolicy),
    })
    .unwrap_or_else(|error| panic!("haex-crdt opens the brain schema: {error}"))
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|conn| Ok(conn.query_row(sql, [], |row| row.get(0))?))
        .unwrap()
}

#[test]
fn haex_crdt_applies_the_shared_migrations_and_opens_them_again() {
    let scratch = Scratch::new("reopen");
    drop(open(&scratch.0));
    let db = open(&scratch.0);
    let applied = count(
        &db,
        "SELECT count(*) FROM haex_app_migrations_no_sync WHERE migration_name LIKE 'brain_%'",
    );
    assert_eq!(applied, migrate::shared_migrations().unwrap().len() as i64);
}

#[test]
fn a_row_lands_in_every_synchronised_table_under_haex_crdt_triggers() {
    let scratch = Scratch::new("rows");
    let db = open(&scratch.0);
    db.write(|tx| {
        tx.execute(
            "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
            &[&common::DEVICE],
        )?;
        for (table, columns, row) in ROWS {
            let values = synced_rows::values(row);
            tx.execute(
                &format!("INSERT INTO {table} ({columns}) VALUES ({values})"),
                &[],
            )?;
        }
        Ok(())
    })
    .unwrap_or_else(|error| panic!("a row lands in every synchronised table: {error}"));

    for table in common::crdt::synced_tables() {
        let rows = count(&db, &format!("SELECT count(*) FROM {table}"));
        let unstamped = count(
            &db,
            &format!("SELECT count(*) FROM {table} WHERE haex_hlc_no_sync IS NULL"),
        );
        assert!(rows > 0, "{table} has a row");
        assert_eq!(unstamped, 0, "haex-crdt stamped every row of {table}");
    }
}
