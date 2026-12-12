//! Applies the numbered shared migration files of `schema/` to a connection.
//!
//! Only `NNNN_name.sql` files are migrations. They run in number order, each in one transaction,
//! and the applied version is recorded. A file never runs twice, and a file numbered lower than
//! the highest applied version is refused: numbers are final once merged. The CLI applies
//! `cli_known_devices.sql` separately and first; the vault includes only the numbered files.

use rusqlite::{
    hooks::{AuthAction, Authorization},
    Connection, Transaction,
};
use thiserror::Error;

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod migrate_tests;

include!(concat!(env!("OUT_DIR"), "/schema_files.rs"));

const CLI_KNOWN_DEVICES: &str = "cli_known_devices.sql";

const CREATE_LEDGER: &str = "CREATE TABLE IF NOT EXISTS brain_schema_migrations (
    version INTEGER PRIMARY KEY NOT NULL,
    name    TEXT NOT NULL
)";

/// One numbered migration file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migration<'a> {
    pub version: u32,
    pub name: &'a str,
    pub sql: &'a str,
}

#[derive(Debug, Error)]
pub enum MigrateError {
    #[error("two migration files are numbered {version:04}")]
    DuplicateNumber { version: u32 },
    #[error(
        "migration {version:04} is numbered lower than the highest applied version {highest:04}"
    )]
    LowerThanApplied { version: u32, highest: u32 },
    #[error("migration {name} failed: {source}")]
    Failed {
        version: u32,
        name: String,
        source: rusqlite::Error,
    },
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
}

/// The version of a file named `NNNN_name.sql` (four digits, underscore, a name), else `None`.
fn version_of(file_name: &str) -> Option<u32> {
    let stem = file_name.strip_suffix(".sql")?;
    let (number, name) = stem.split_once('_')?;
    let is_number = number.len() == 4 && number.bytes().all(|b| b.is_ascii_digit());
    if is_number && !name.is_empty() {
        number.parse().ok()
    } else {
        None
    }
}

/// The numbered files among `files` (name, content), sorted by number.
pub fn select_numbered<'a>(
    files: &[(&'a str, &'a str)],
) -> Result<Vec<Migration<'a>>, MigrateError> {
    let mut migrations: Vec<Migration<'a>> = files
        .iter()
        .filter_map(|(name, sql)| version_of(name).map(|version| Migration { version, name, sql }))
        .collect();
    sort_unique(&mut migrations)?;
    Ok(migrations)
}

fn sort_unique(migrations: &mut [Migration<'_>]) -> Result<(), MigrateError> {
    migrations.sort_by_key(|m| m.version);
    match migrations
        .windows(2)
        .find(|pair| pair[0].version == pair[1].version)
    {
        Some(pair) => Err(MigrateError::DuplicateNumber {
            version: pair[0].version,
        }),
        None => Ok(()),
    }
}

fn execute_migration(tx: &Transaction<'_>, sql: &str) -> rusqlite::Result<()> {
    tx.authorizer(Some(deny_migration_transaction_control))?;
    let result = tx.execute_batch(sql);
    tx.authorizer(None::<fn(rusqlite::hooks::AuthContext<'_>) -> Authorization>)?;
    result
}

fn deny_migration_transaction_control(context: rusqlite::hooks::AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Transaction { .. } | AuthAction::Savepoint { .. } => Authorization::Deny,
        _ => Authorization::Allow,
    }
}

/// The numbered migrations that ship in `schema/`, the same ones the vault includes.
pub fn shared_migrations() -> Result<Vec<Migration<'static>>, MigrateError> {
    select_numbered(SCHEMA_FILES)
}

/// Creates the `known_devices` stub of the CLI host. Safe to repeat.
pub fn apply_cli_known_devices(conn: &Connection) -> Result<(), MigrateError> {
    let sql = SCHEMA_FILES
        .iter()
        .find(|(name, _)| *name == CLI_KNOWN_DEVICES)
        .map(|(_, sql)| *sql)
        .expect("schema/cli_known_devices.sql ships with the crate");
    conn.execute_batch(sql)?;
    Ok(())
}

/// Versions recorded as applied, ascending.
pub fn applied_versions(conn: &Connection) -> Result<Vec<u32>, MigrateError> {
    conn.execute_batch(CREATE_LEDGER)?;
    let mut stmt = conn.prepare("SELECT version FROM brain_schema_migrations ORDER BY version")?;
    let versions = stmt
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<u32>, _>>()?;
    Ok(versions)
}

/// Applies every migration that has not run yet and returns the versions it applied.
///
/// Fails before running anything when a pending file is numbered lower than the highest applied
/// version. A file that fails is rolled back and not recorded; earlier files stay applied.
pub fn migrate(
    conn: &mut Connection,
    migrations: &[Migration<'_>],
) -> Result<Vec<u32>, MigrateError> {
    let mut ordered = migrations.to_vec();
    sort_unique(&mut ordered)?;

    let applied = applied_versions(conn)?;
    let highest = applied.last().copied();
    let pending: Vec<_> = ordered
        .iter()
        .filter(|m| !applied.contains(&m.version))
        .collect();
    if let Some(highest) = highest {
        if let Some(low) = pending.iter().find(|m| m.version < highest) {
            return Err(MigrateError::LowerThanApplied {
                version: low.version,
                highest,
            });
        }
    }

    let mut done = Vec::new();
    for migration in pending {
        let tx = conn.transaction()?;
        execute_migration(&tx, migration.sql).map_err(|source| MigrateError::Failed {
            version: migration.version,
            name: migration.name.to_owned(),
            source,
        })?;
        tx.execute(
            "INSERT INTO brain_schema_migrations (version, name) VALUES (?1, ?2)",
            (migration.version, migration.name),
        )?;
        tx.commit()?;
        done.push(migration.version);
    }
    Ok(done)
}
