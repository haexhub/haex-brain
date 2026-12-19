//! The database the host lends brain (research R17): queries that run both inside a write
//! transaction and on haex-crdt's read-only view, and the host's transactions.
//!
//! Readers take `&mut impl Query`, so one function serves a read and a read inside a write;
//! writers take `&mut CrdtTransaction`. Brain opens no transaction itself: operations that need
//! several ask the host's [`Transactions`], which the vault implements on its database handle.

use haex_crdt::{CrdtTransaction, Database, ReadOnlyConnection};
use rusqlite::{Connection, OptionalExtension, Row, ToSql};

use crate::error::{StoreError, StoreResult};

/// A connection that can run queries: a [`CrdtTransaction`] or a [`Reader`].
pub trait Query {
    /// Runs a query expected to return at most one row; `None` when it returns none.
    fn query_row<T, F>(&mut self, sql: &str, params: &[&dyn ToSql], f: F) -> StoreResult<Option<T>>
    where
        F: FnOnce(&Row<'_>) -> rusqlite::Result<T>;

    /// Runs a query and maps every returned row.
    fn query_map<T, F>(&mut self, sql: &str, params: &[&dyn ToSql], f: F) -> StoreResult<Vec<T>>
    where
        F: FnMut(&Row<'_>) -> rusqlite::Result<T>;
}

impl Query for CrdtTransaction<'_> {
    fn query_row<T, F>(&mut self, sql: &str, params: &[&dyn ToSql], f: F) -> StoreResult<Option<T>>
    where
        F: FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    {
        Ok(CrdtTransaction::query_row(self, sql, params, f)?)
    }

    fn query_map<T, F>(&mut self, sql: &str, params: &[&dyn ToSql], f: F) -> StoreResult<Vec<T>>
    where
        F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
    {
        Ok(CrdtTransaction::query_map(self, sql, params, f)?)
    }
}

/// haex-crdt's read-only view behind the [`Query`] interface.
pub struct Reader<'a, 'c> {
    conn: &'a ReadOnlyConnection<'c>,
}

impl<'a, 'c> Reader<'a, 'c> {
    /// Wraps the view `Database::read` hands its closure.
    pub fn new(conn: &'a ReadOnlyConnection<'c>) -> Self {
        Self { conn }
    }
}

impl Query for Reader<'_, '_> {
    fn query_row<T, F>(&mut self, sql: &str, params: &[&dyn ToSql], f: F) -> StoreResult<Option<T>>
    where
        F: FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    {
        Ok(self.conn.query_row(sql, params, f).optional()?)
    }

    fn query_map<T, F>(&mut self, sql: &str, params: &[&dyn ToSql], f: F) -> StoreResult<Vec<T>>
    where
        F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
    {
        Ok(self.conn.query_map(sql, params, f)?)
    }
}

/// A plain SQLite connection behind the [`Query`] interface, as in the vault's storage. A bridge
/// for the writers and the facade that still hold a `Connection`; it goes once they take the
/// host's transactions (research R17, pull request 3). Public only because the facade and the
/// tests are other crates.
pub struct Raw<'a>(pub &'a Connection);

impl Query for Raw<'_> {
    fn query_row<T, F>(&mut self, sql: &str, params: &[&dyn ToSql], f: F) -> StoreResult<Option<T>>
    where
        F: FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    {
        Ok(self.0.query_row(sql, params, f).optional()?)
    }

    fn query_map<T, F>(&mut self, sql: &str, params: &[&dyn ToSql], f: F) -> StoreResult<Vec<T>>
    where
        F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
    {
        let mut statement = self.0.prepare(sql)?;
        let rows = statement.query_map(params, f)?;
        Ok(rows.collect::<rusqlite::Result<Vec<T>>>()?)
    }
}

/// The host's database, for operations that need more than one transaction. Each call runs its
/// closure in one transaction the host opens and owns; the caller's error comes back as it was
/// raised, and an error of haex-crdt itself as [`StoreError::Crdt`].
pub trait Transactions {
    /// Runs `f` on the read-only view.
    fn read<R, E>(&self, f: impl FnOnce(&mut Reader<'_, '_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static;

    /// Runs `f` in one write transaction: it commits when `f` returns `Ok` and rolls back on
    /// `Err`.
    fn write<R, E>(&self, f: impl FnOnce(&mut CrdtTransaction<'_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static;
}

impl Transactions for Database {
    fn read<R, E>(&self, f: impl FnOnce(&mut Reader<'_, '_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        handed_back(Database::read(self, |conn| {
            f(&mut Reader::new(conn)).map_err(haex_crdt::Error::consumer)
        }))
    }

    fn write<R, E>(&self, f: impl FnOnce(&mut CrdtTransaction<'_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        handed_back(Database::write(self, |tx| {
            f(tx).map_err(haex_crdt::Error::consumer)
        }))
    }
}

/// The caller's error, which travelled through haex-crdt as a consumer error so the transaction
/// rolled back; any other error of haex-crdt becomes [`StoreError::Crdt`].
fn handed_back<R, E>(result: haex_crdt::Result<R>) -> Result<R, E>
where
    E: From<StoreError> + std::error::Error + Send + Sync + 'static,
{
    result.map_err(|error| match error {
        haex_crdt::Error::Consumer(boxed) => match boxed.downcast::<E>() {
            Ok(own) => *own,
            Err(other) => E::from(StoreError::Crdt(haex_crdt::Error::Consumer(other))),
        },
        other => E::from(StoreError::Crdt(other)),
    })
}
