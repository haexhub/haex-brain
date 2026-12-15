//! What haex-crdt does to a synchronised table, rebuilt here so the schema is tested against it
//! without depending on the crate. Names, types and SQL shapes follow haex-crdt: the metadata
//! columns of `ensure_crdt_columns` and the AFTER INSERT trigger of
//! `generate_insert_trigger_sql` (`src/crdt/trigger/mod.rs`), its bookkeeping tables
//! (`src/db/migrations/sql/0001_crdt_bootstrap.sql`), and the UPDATE its apply step writes
//! (`write_update` in `src/crdt/apply/write.rs`).

#![allow(dead_code)]

use brain_store::migrate;
use rusqlite::Connection;

/// The row's hybrid logical clock.
pub const HLC: &str = "haex_hlc_no_sync";
/// The clock of each tracked column, as a JSON map.
pub const COLUMN_HLCS: &str = "haex_column_hlcs_no_sync";
/// The signature of each tracked column, as a JSON map.
pub const COLUMN_SIGS: &str = "haex_column_sigs_no_sync";

const BOOKKEEPING: &str = "
    CREATE TABLE haex_crdt_configs_no_sync (
        key TEXT PRIMARY KEY NOT NULL,
        type TEXT NOT NULL,
        value TEXT NOT NULL
    );
    CREATE TABLE haex_crdt_dirty_tables_no_sync (
        table_name TEXT PRIMARY KEY NOT NULL,
        last_modified TEXT
    );";

/// The tables of the shared migrations that haex-crdt tracks: every ordinary table whose name
/// does not end in `_no_sync`. Virtual tables and their shadow tables are not ordinary.
pub fn synced_tables() -> Vec<String> {
    let conn = Connection::open_in_memory().unwrap();
    for migration in migrate::shared_migrations().unwrap() {
        conn.execute_batch(migration.sql).unwrap();
    }
    let mut stmt = conn
        .prepare(
            "SELECT name FROM pragma_table_list
             WHERE schema = 'main' AND type = 'table' ORDER BY name",
        )
        .unwrap();
    stmt.query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .filter(|name| !name.starts_with("sqlite_") && !name.ends_with("_no_sync"))
        .collect()
}

/// The columns of `table`, without the metadata columns, in table order.
pub fn domain_columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
        .unwrap();
    stmt.query_map([table], |row| row.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .filter(|name| ![HLC, COLUMN_HLCS, COLUMN_SIGS].contains(&name.as_str()))
        .collect()
}

fn primary_key(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk")
        .unwrap();
    stmt.query_map([table], |row| row.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// haex-crdt's AFTER INSERT trigger: it records the clock of every tracked column by updating
/// the row it just inserted.
fn insert_trigger(table: &str, tracked: &[String], key: &[String]) -> String {
    let pairs: Vec<String> = tracked
        .iter()
        .map(|column| format!("'{column}', NEW.\"{HLC}\""))
        .collect();
    let map = if pairs.is_empty() {
        "'{}'".to_owned()
    } else {
        format!("json_object({})", pairs.join(", "))
    };
    let row = key
        .iter()
        .map(|column| format!("\"{column}\" = NEW.\"{column}\""))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!(
        "CREATE TRIGGER \"z_dirty_{table}_insert\" AFTER INSERT ON \"{table}\" FOR EACH ROW
         WHEN NEW.{HLC} IS NOT NULL
             AND COALESCE((SELECT value FROM haex_crdt_configs_no_sync
                           WHERE key = 'triggers_enabled'), '1') = '1'
         BEGIN
             UPDATE \"{table}\" SET {COLUMN_HLCS} = {map} WHERE {row};
             INSERT INTO haex_crdt_dirty_tables_no_sync (table_name, last_modified)
             VALUES ('{table}', datetime('now'))
             ON CONFLICT (table_name) DO UPDATE SET last_modified = excluded.last_modified;
         END;"
    )
}

/// Gives every synchronised table haex-crdt's metadata columns and AFTER INSERT trigger.
pub fn install(conn: &Connection) {
    conn.execute_batch(BOOKKEEPING).unwrap();
    for table in synced_tables() {
        conn.execute_batch(&format!(
            "ALTER TABLE \"{table}\" ADD COLUMN \"{HLC}\" TEXT;
             ALTER TABLE \"{table}\" ADD COLUMN \"{COLUMN_HLCS}\" TEXT NOT NULL DEFAULT '{{}}';
             ALTER TABLE \"{table}\" ADD COLUMN \"{COLUMN_SIGS}\" TEXT NOT NULL DEFAULT '{{}}';"
        ))
        .unwrap();
        let key = primary_key(conn, &table);
        let tracked: Vec<String> = domain_columns(conn, &table)
            .into_iter()
            .filter(|column| !key.contains(column))
            .collect();
        conn.execute_batch(&insert_trigger(&table, &tracked, &key))
            .unwrap();
    }
}

/// Whether haex-crdt's insert trigger ran to its end for `table`.
pub fn marked_dirty(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT count(*) > 0 FROM haex_crdt_dirty_tables_no_sync WHERE table_name = ?1",
        [table],
        |row| row.get(0),
    )
    .unwrap()
}

/// Closes the gate every haex-crdt trigger consults, as its apply step does before it writes
/// remote rows and their metadata itself.
pub fn disable_triggers(conn: &Connection) {
    conn.execute(
        "INSERT INTO haex_crdt_configs_no_sync (key, type, value)
         VALUES ('triggers_enabled', 'system', '0')
         ON CONFLICT (key) DO UPDATE SET value = '0'",
        [],
    )
    .unwrap();
}
