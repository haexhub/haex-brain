//! The numbered shared migration files of `schema/`.
//!
//! Only `NNNN_name.sql` files are migrations, in number order; numbers are final once merged.
//! The vault feeds them to its haex-crdt migration engine after its `known_devices` table, and its
//! ledger records what ran: brain keeps no ledger of its own (research R17).

use thiserror::Error;

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod migrate_tests;

include!(concat!(env!("OUT_DIR"), "/schema_files.rs"));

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

/// The numbered migrations that ship in `schema/`, the same ones the vault includes.
pub fn shared_migrations() -> Result<Vec<Migration<'static>>, MigrateError> {
    select_numbered(SCHEMA_FILES)
}
