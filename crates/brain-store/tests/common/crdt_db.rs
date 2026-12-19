//! A haex-crdt database as haex-vault opens one, for tests: in a scratch directory, with the test
//! signer, a raw test key, and the vault's `known_devices` table before the shared migrations
//! (research R17). Self-contained, so the tests of brain-kb can include it by path.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use brain_store::migrate;
use haex_crdt::{
    ConnectionContext, Database, DatabaseConfig, MigrationName, SqlCipherKey, StaticDeviceId,
    StaticMigrationSource, TestSigner, DEFAULT_TRIGGER_VERSION,
};
use rusqlite::Connection;
use uuid::Uuid;

/// The test's `known_devices` table, shared with the tests of brain-kb.
pub const KNOWN_DEVICES: &str = include_str!("known_devices.sql");

/// A raw SQLCipher key of 32 bytes, which skips the key derivation of a passphrase.
fn test_key_text() -> String {
    format!("x'{}'", "ab".repeat(32))
}

fn test_key() -> SqlCipherKey {
    SqlCipherKey::new(test_key_text())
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

    /// A plain connection to the same file, beside haex-crdt's own, for the writers that still
    /// take a `Connection` until they take the host's transactions (research R17, pull request
    /// 3). Its rows carry no HLC; the readers under test read them through `db`.
    pub fn plain(&self) -> Connection {
        haex_crdt::open_and_init_db(
            self.scratch.0.join("vault.db").to_str().unwrap(),
            &test_key_text(),
            false,
            self.db.hlc().clone(),
            Arc::new(TestSigner::new("brain")),
            ConnectionContext::new(),
        )
        .unwrap()
    }
}
