//! The database interface of `brain_store::db` on a haex-crdt database: one reader serves a
//! write transaction and the read view, and the host's transactions commit, roll back and hand
//! back the caller's errors (research R17).

mod common;

use brain_store::db::{Query, Transactions};
use brain_store::{StoreError, StoreResult};
use common::crdt_db::TestDb;
use common::{DEVICE, OTHER_DEVICE, UNKNOWN_DEVICE};
use haex_crdt::CrdtTransaction;
use thiserror::Error;

/// An error of a caller above the store, as `brain-kb` has one.
#[derive(Debug, Error)]
enum CallerError {
    #[error("refused by the caller")]
    Refused,
    #[error(transparent)]
    Store(#[from] StoreError),
}

fn register(tx: &mut CrdtTransaction<'_>, device: &str) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
        &[&device],
    )?;
    Ok(())
}

fn devices(db: &mut impl Query) -> StoreResult<Vec<String>> {
    db.query_map(
        "SELECT vault_device_uuid FROM known_devices ORDER BY vault_device_uuid",
        &[],
        |row| row.get(0),
    )
}

fn device(db: &mut impl Query, id: &str) -> StoreResult<Option<String>> {
    db.query_row(
        "SELECT vault_device_uuid FROM known_devices WHERE vault_device_uuid = ?1",
        &[&id],
        |row| row.get(0),
    )
}

fn read_devices(test: &TestDb) -> Vec<String> {
    Transactions::read(&test.db, |reader| devices(reader)).unwrap()
}

#[test]
fn a_query_reads_the_same_rows_inside_a_write_and_on_the_read_view() {
    let test = TestDb::new("query");
    let in_write = Transactions::write(&test.db, |tx| -> StoreResult<_> {
        register(tx, DEVICE)?;
        register(tx, OTHER_DEVICE)?;
        Ok((
            devices(tx)?,
            device(tx, DEVICE)?,
            device(tx, UNKNOWN_DEVICE)?,
        ))
    })
    .unwrap();
    let on_view = Transactions::read(&test.db, |reader| -> StoreResult<_> {
        Ok((
            devices(reader)?,
            device(reader, DEVICE)?,
            device(reader, UNKNOWN_DEVICE)?,
        ))
    })
    .unwrap();

    assert_eq!(in_write, on_view);
    assert_eq!(in_write.0, [DEVICE, OTHER_DEVICE]);
    assert_eq!(in_write.1.as_deref(), Some(DEVICE));
    assert_eq!(in_write.2, None);
}

#[test]
fn a_write_commits_when_its_closure_succeeds() {
    let test = TestDb::new("commit");
    Transactions::write(&test.db, |tx| register(tx, DEVICE)).unwrap();
    assert_eq!(read_devices(&test), [DEVICE]);
}

#[test]
fn a_write_rolls_back_when_its_closure_fails() {
    let test = TestDb::new("rollback");
    let result = Transactions::write(&test.db, |tx| -> StoreResult<()> {
        register(tx, DEVICE)?;
        Err(StoreError::NotFound {
            what: "page",
            id: "p1".to_owned(),
        })
    });
    assert!(result.is_err());
    assert!(read_devices(&test).is_empty());
}

#[test]
fn a_brain_error_inside_a_write_comes_back_as_itself() {
    let test = TestDb::new("brain-error");
    let error = Transactions::write(&test.db, |tx| -> StoreResult<()> {
        register(tx, DEVICE)?;
        Err(StoreError::NotFound {
            what: "page",
            id: "p1".to_owned(),
        })
    })
    .unwrap_err();
    assert!(
        matches!(&error, StoreError::NotFound { what: "page", id } if id == "p1"),
        "{error:?}"
    );

    let error = Transactions::write(&test.db, |tx| -> Result<(), CallerError> {
        register(tx, DEVICE)?;
        Err(CallerError::Refused)
    })
    .unwrap_err();
    assert!(matches!(error, CallerError::Refused), "{error:?}");
    assert!(read_devices(&test).is_empty());
}

#[test]
fn a_haex_crdt_error_inside_a_write_comes_back_as_a_crdt_store_error() {
    let test = TestDb::new("crdt-error");
    let error = Transactions::write(&test.db, |tx| -> StoreResult<()> {
        register(tx, DEVICE)?;
        tx.execute("SAVEPOINT brain", &[])?;
        Ok(())
    })
    .unwrap_err();
    assert!(matches!(error, StoreError::Crdt(_)), "{error:?}");

    let error = Transactions::write(&test.db, |tx| -> Result<(), CallerError> {
        register(tx, DEVICE)?;
        tx.execute("SAVEPOINT brain", &[])
            .map_err(StoreError::from)?;
        Ok(())
    })
    .unwrap_err();
    assert!(
        matches!(error, CallerError::Store(StoreError::Crdt(_))),
        "{error:?}"
    );
    assert!(read_devices(&test).is_empty());
}

#[test]
fn a_query_error_in_a_write_is_a_crdt_error_and_on_the_read_view_an_sql_error() {
    let test = TestDb::new("query-error");
    let in_write = Transactions::write(&test.db, |tx| query_missing(tx).map(|_| ())).unwrap_err();
    assert!(matches!(in_write, StoreError::Crdt(_)), "{in_write:?}");

    let on_view =
        Transactions::read(&test.db, |reader| query_missing(reader).map(|_| ())).unwrap_err();
    assert!(matches!(on_view, StoreError::Sql(_)), "{on_view:?}");
}

fn query_missing(db: &mut impl Query) -> StoreResult<Option<i64>> {
    db.query_row("SELECT nothing FROM no_such_table", &[], |row| row.get(0))
}

#[test]
fn a_read_hands_back_the_callers_error() {
    let test = TestDb::new("read-error");
    let error = Transactions::read(&test.db, |reader| -> Result<(), CallerError> {
        devices(reader)?;
        Err(CallerError::Refused)
    })
    .unwrap_err();
    assert!(matches!(error, CallerError::Refused), "{error:?}");
}
