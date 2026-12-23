//! Existing databases recorded 0000 to 0004 with inline UNIQUE rules, which haex-crdt 0.9 refuses.
//! The later migrations rebuild those tables without changing a row, its clocks or its signatures.

mod common;

use std::collections::BTreeMap;

use brain_store::migrate;
use common::crdt::{self, COLUMN_HLCS, COLUMN_SIGS, HLC};
use common::{synced_rows, DEVICE, KNOWN_DEVICES};
use haex_crdt::{run_migrations, MigrationName, StaticMigrationSource};
use rusqlite::types::Value;
use rusqlite::Connection;

/// The last migration that shipped with inline UNIQUE rules.
const LAST_INLINE: u32 = 4;

/// The vault's migration source with the brain migrations up to `last`.
fn source_up_to(last: u32) -> StaticMigrationSource {
    let mut migrations = BTreeMap::from([(
        MigrationName::from("0002_known_devices"),
        KNOWN_DEVICES.to_owned(),
    )]);
    for migration in migrate::shared_migrations().unwrap() {
        if migration.version <= last {
            let stem = migration.name.trim_end_matches(".sql");
            migrations.insert(
                MigrationName::from(format!("brain_{stem}")),
                migration.sql.to_owned(),
            );
        }
    }
    StaticMigrationSource(migrations)
}

/// Every row of `table` as column name to value, metadata columns included.
fn rows(conn: &Connection, table: &str) -> Vec<BTreeMap<String, String>> {
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY 1"))
        .unwrap();
    let names: Vec<String> = stmt.column_names().iter().map(|n| n.to_string()).collect();
    stmt.query_map([], |row| {
        names
            .iter()
            .enumerate()
            .map(|(i, name)| Ok((name.clone(), format!("{:?}", row.get::<_, Value>(i)?))))
            .collect()
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn contents(conn: &Connection) -> BTreeMap<String, Vec<BTreeMap<String, String>>> {
    crdt::synced_tables()
        .into_iter()
        .map(|table| {
            let rows = rows(conn, &table);
            (table, rows)
        })
        .collect()
}

/// Synchronised tables that still have an inline UNIQUE rule.
fn tables_with_inline_unique(conn: &Connection) -> Vec<String> {
    crdt::synced_tables()
        .into_iter()
        .filter(|table| {
            conn.query_row(
                "SELECT count(*) > 0 FROM pragma_index_list(?1) WHERE origin = 'u'",
                [table],
                |row| row.get(0),
            )
            .unwrap()
        })
        .collect()
}

#[test]
fn an_upgrade_keeps_every_row_with_its_clocks_and_signatures() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&mut conn, &source_up_to(LAST_INLINE)).unwrap();
    assert!(!tables_with_inline_unique(&conn).is_empty());
    conn.execute(
        "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)",
        [DEVICE],
    )
    .unwrap();
    let metadata = [
        (HLC, "row-clock"),
        (COLUMN_HLCS, "{\"c\":\"column-clock\"}"),
        (COLUMN_SIGS, "{\"c\":\"signature\"}"),
    ];
    let failures = synced_rows::insert_all(&conn, &metadata);
    assert!(failures.is_empty(), "{failures:#?}");
    let before = contents(&conn);

    run_migrations(&mut conn, &source_up_to(u32::MAX)).unwrap();

    assert_eq!(contents(&conn), before);
    assert_eq!(tables_with_inline_unique(&conn), Vec::<String>::new());
}

/// A vault records the digest of each migration it applied and refuses to open once the content
/// differs, so a shipped file never changes: a schema change goes into a new number.
#[test]
fn shipped_migrations_keep_their_content() {
    let shipped = [
        (
            "0000_base.sql",
            "e7821896aa6cc592171661fc978074477ad5934be93a0e20f93da986a6ad0ea9",
        ),
        (
            "0001_wiki.sql",
            "5d56e6ead2da33e535d05a5b8d633da12c2a79cebc47da5ae833ac04f2938518",
        ),
        (
            "0002_sources.sql",
            "a536f1944f07d606c2081e7e6feaf0f6482bddeba936a79609895458db19c81c",
        ),
        (
            "0003_page_link_immutability.sql",
            "0ffdac11bcd2589b85d40b492e12884fdbe85340fe864b9fb8c022b6c7dc2abd",
        ),
        (
            "0004_page_text.sql",
            "30aa73bd450c22d5a041665989d55724b383828d1cdd00ade739f50b8bff6d13",
        ),
        (
            "0005_wiki_merge_indexes.sql",
            "621211ce1249e07e4857cd2fa0bdd4692cb2ddb17f9e2d4e4cdb1ce02b84d61c",
        ),
        (
            "0006_source_merge_indexes.sql",
            "94c494edba69d10c040c5976fd0203b0855df88734c1ef3103ba199a65569cf4",
        ),
        (
            "0007_page_text_merge_indexes.sql",
            "34d060bab48bcb533119a22f6c44c0c0db3633904b06c896aac9e58a1aecdaa5",
        ),
    ];
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&mut conn, &source_up_to(u32::MAX)).unwrap();
    for (name, digest) in shipped {
        let recorded: String = conn
            .query_row(
                "SELECT sha256_digest FROM haex_app_migrations_no_sync WHERE migration_name = ?1",
                [format!("brain_{}", name.trim_end_matches(".sql"))],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(recorded, digest, "{name}");
    }
}
