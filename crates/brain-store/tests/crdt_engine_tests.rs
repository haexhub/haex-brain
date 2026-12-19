//! The shared migrations under haex-crdt itself (T141l), as haex-vault applies them: its migration
//! engine runs them after a `known_devices` table, one statement per breakpoint, through its
//! parser, and every open installs its triggers only on synchronised tables keyed by one `NOT NULL`
//! column that is no foreign key. A row then lands in every synchronised table under those
//! triggers.

mod common;

use brain_store::migrate;
use common::crdt_db::{open, Scratch};
use common::synced_rows::{self, ROWS};
use haex_crdt::Database;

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
