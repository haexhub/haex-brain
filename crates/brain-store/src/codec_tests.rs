use rusqlite::Connection;

use super::*;

/// A connection whose child rows name their parent through a deferred foreign key, so a
/// missing parent fails only when the transaction commits.
fn deferred_foreign_key() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE parent (id INTEGER PRIMARY KEY);
         CREATE TABLE child (
             id INTEGER PRIMARY KEY,
             parent_id INTEGER NOT NULL
                 REFERENCES parent (id) DEFERRABLE INITIALLY DEFERRED
         );",
    )
    .unwrap();
    conn
}

fn children(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM child", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_failed_release_leaves_no_transaction_open_and_no_writes_behind() {
    let conn = deferred_foreign_key();
    // On an autocommit connection the outermost RELEASE commits, and the deferred foreign key
    // makes that commit fail.
    let result = with_savepoint(&conn, || {
        conn.execute("INSERT INTO child (id, parent_id) VALUES (1, 99)", [])?;
        Ok(())
    });
    assert!(result.is_err(), "{result:?}");
    assert!(conn.is_autocommit(), "a transaction is still open");
    assert_eq!(children(&conn), 0);
}

#[test]
fn a_successful_operation_is_committed() {
    let conn = deferred_foreign_key();
    with_savepoint(&conn, || {
        conn.execute_batch(
            "INSERT INTO parent (id) VALUES (1);
             INSERT INTO child (id, parent_id) VALUES (1, 1);",
        )?;
        Ok(())
    })
    .unwrap();
    assert!(conn.is_autocommit());
    assert_eq!(children(&conn), 1);
}
