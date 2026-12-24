//! A haex-crdt database as haex-vault opens one, for tests: in a scratch directory, with the test
//! signer, a raw test key, and the vault's `known_devices` table before the shared migrations
//! (research R17). Self-contained, so the tests of brain-kb can include it by path. A [`TestDb`]
//! is the host's [`Transactions`], as the vault's database is.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use brain_store::db::{CrdtTransaction, Reader, Transactions};
use brain_store::{migrate, StoreError};
use haex_crdt::{
    Database, DatabaseConfig, MigrationName, SqlCipherKey, StaticDeviceId, StaticMigrationSource,
    TestSigner, DEFAULT_TRIGGER_VERSION,
};
use rusqlite::types::FromSql;
use rusqlite::{Row, ToSql};
use uuid::Uuid;

/// The test's `known_devices` table, shared with the tests of brain-kb.
pub const KNOWN_DEVICES: &str = include_str!("known_devices.sql");

/// A raw SQLCipher key of 32 bytes, which skips the key derivation of a passphrase, as the text a
/// plain connection gives `PRAGMA key`.
pub fn raw_test_key() -> String {
    format!("x'{}'", "ab".repeat(32))
}

fn test_key() -> SqlCipherKey {
    SqlCipherKey::new(raw_test_key())
}

/// A scratch directory removed when the test ends.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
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

/// `known_devices` first, as the vault creates it in a migration of its own that sorts before
/// every brain migration, then the brain's migrations under the names the vault gives them.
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

/// Opens, or creates, the database in `dir` and applies the pending migrations.
pub fn open(dir: &Path) -> Database {
    Database::open(DatabaseConfig {
        path: dir.join("vault.db"),
        key: test_key(),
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

/// A fresh database with its scratch directory; the database closes before the directory goes.
pub struct TestDb {
    pub db: Database,
    scratch: Scratch,
}

impl TestDb {
    pub fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        Self {
            db: open(&scratch.0),
            scratch,
        }
    }

    /// A fresh database with `devices` registered in `known_devices`.
    pub fn with_devices(name: &str, devices: &[&str]) -> Self {
        let test = Self::new(name);
        Transactions::write(&test, |tx| -> Result<(), StoreError> {
            for device in devices {
                tx.execute(
                    "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
                    &[device],
                )?;
            }
            Ok(())
        })
        .unwrap();
        test
    }

    /// The one row a query returns, mapped by `f`, read on the read view.
    pub fn row<T>(
        &self,
        sql: &str,
        params: &[&dyn ToSql],
        f: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> T {
        Transactions::read(self, |db| -> Result<T, StoreError> {
            Ok(brain_store::db::Query::query_row(db, sql, params, f)?
                .unwrap_or_else(|| panic!("a row for {sql}")))
        })
        .unwrap()
    }

    /// Every row a query returns, mapped by `f`, read on the read view.
    pub fn all<T>(
        &self,
        sql: &str,
        params: &[&dyn ToSql],
        f: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Vec<T> {
        Transactions::read(self, |db| -> Result<Vec<T>, StoreError> {
            brain_store::db::Query::query_map(db, sql, params, f)
        })
        .unwrap()
    }

    /// The first column of the one row a query returns, read on the read view.
    pub fn one<T: FromSql>(&self, sql: &str, params: &[&dyn ToSql]) -> T {
        self.row(sql, params, |row| row.get(0))
    }

    /// The single number a query returns, read on the read view.
    pub fn count(&self, sql: &str, params: &[&dyn ToSql]) -> i64 {
        self.one(sql, params)
    }

    /// Runs one statement in a write transaction of its own.
    pub fn execute(&self, sql: &str, params: &[&dyn ToSql]) -> Result<usize, StoreError> {
        Transactions::write(self, |tx| -> Result<usize, StoreError> {
            Ok(tx.execute(sql, params)?)
        })
    }

    /// The number of rows of `table`.
    pub fn rows(&self, table: &str) -> i64 {
        self.count(&format!("SELECT count(*) FROM {table}"), &[])
    }
}

impl Transactions for TestDb {
    fn read<R, E>(&self, f: impl FnOnce(&mut Reader<'_, '_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        Transactions::read(&self.db, f)
    }

    fn write<R, E>(&self, f: impl FnOnce(&mut CrdtTransaction<'_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        Transactions::write(&self.db, f)
    }
}
