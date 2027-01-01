//! Existing databases recorded 0000 to 0004 with inline UNIQUE rules, which haex-crdt 0.9 refuses.
//! The later migrations rebuild those tables without changing a row, its clocks or its signatures.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use brain_store::migrate;
use common::crdt::{self, COLUMN_HLCS, COLUMN_SIGS, HLC};
use common::crdt_db::{self, Scratch};
use common::{synced_rows, DEVICE, KNOWN_DEVICES};
use haex_crdt::{run_migrations, MigrationName, StaticMigrationSource};
use rusqlite::types::Value;
use rusqlite::Connection;
use uuid::Uuid;

/// The last migration that shipped with inline UNIQUE rules.
const LAST_INLINE: u32 = 4;

/// Synchronised tables that later migrations add; an upgrade has nothing to keep in them.
const ADDED: [&str; 9] = [
    "disagreement",
    "disagreement_settlement",
    "model_identity",
    "model_record",
    "model_record_input",
    "user_position",
    "user_position_claim",
    "page_name",
    "page_trash",
];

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

/// Every row of `table` as column name to value, metadata columns included except `skip`.
fn rows(conn: &Connection, table: &str, skip: &[&str]) -> Vec<BTreeMap<String, String>> {
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY 1"))
        .unwrap();
    let names: Vec<String> = stmt.column_names().iter().map(|n| n.to_string()).collect();
    stmt.query_map([], |row| {
        names
            .iter()
            .enumerate()
            .filter(|(_, name)| !skip.contains(&name.as_str()))
            .map(|(i, name)| Ok((name.clone(), format!("{:?}", row.get::<_, Value>(i)?))))
            .collect()
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

type Contents = BTreeMap<String, Vec<BTreeMap<String, String>>>;

fn contents(conn: &Connection, skip: &[&str]) -> Contents {
    crdt::synced_tables()
        .into_iter()
        .filter(|table| !ADDED.contains(&table.as_str()))
        .map(|table| {
            let rows = rows(conn, &table, skip);
            (table, rows)
        })
        .collect()
}

/// `before` with the columns that later migrations add, which are NULL on every earlier row.
fn with_added_columns(mut before: Contents) -> Contents {
    for row in before.get_mut("claim_revision").unwrap() {
        row.insert("position".to_owned(), format!("{:?}", Value::Null));
    }
    before
}

/// Per synchronised table, the columns of each unique index `keep` selects by name and origin.
fn unique_rules(
    conn: &Connection,
    keep: impl Fn(&str, &str) -> bool,
) -> BTreeMap<String, BTreeSet<Vec<String>>> {
    let mut rules = BTreeMap::new();
    for table in crdt::synced_tables() {
        let mut stmt = conn
            .prepare("SELECT name, origin FROM pragma_index_list(?1) WHERE \"unique\" = 1")
            .unwrap();
        let indexes: Vec<(String, String)> = stmt
            .query_map([&table], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let mut columns = BTreeSet::new();
        for (index, _) in indexes.iter().filter(|(n, o)| keep(n, o)) {
            let mut stmt = conn
                .prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")
                .unwrap();
            let names = stmt
                .query_map([index], |row| row.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            columns.insert(names);
        }
        if !columns.is_empty() {
            rules.insert(table, columns);
        }
    }
    rules
}

fn inline_rules(conn: &Connection) -> BTreeMap<String, BTreeSet<Vec<String>>> {
    unique_rules(conn, |_, origin| origin == "u")
}

fn merge_rules(conn: &Connection) -> BTreeMap<String, BTreeSet<Vec<String>>> {
    unique_rules(conn, |name, _| name.ends_with("_merge"))
}

/// Registers the test device and writes a row into every synchronised table that exists yet.
fn fill(conn: &Connection) {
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
    let mut failures = synced_rows::insert_all(conn, &metadata);
    failures.retain(|(table, _)| !ADDED.contains(&table.as_str()));
    assert!(failures.is_empty(), "{failures:#?}");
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
    let inline = inline_rules(&conn);
    assert!(!inline.is_empty());
    assert!(merge_rules(&conn).is_empty());
    fill(&conn);
    let before = contents(&conn, &[]);

    run_migrations(&mut conn, &source_up_to(u32::MAX)).unwrap();

    assert_eq!(contents(&conn, &[]), with_added_columns(before));
    assert_eq!(tables_with_inline_unique(&conn), Vec::<String>::new());
    let mut merge = merge_rules(&conn);
    merge.retain(|table, _| !ADDED.contains(&table.as_str()));
    assert_eq!(
        merge, inline,
        "each inline rule is a merge index over the same columns"
    );
}

/// The vault opens an upgraded store through `Database::open`, which also refuses an unresolvable
/// unique index, signs the rebuilt tables again and sets up their triggers.
#[test]
fn a_store_with_the_inline_rules_opens_after_the_upgrade() {
    let scratch = Scratch::new("merge-index-upgrade");
    let path = scratch.0.join("vault.db");
    let open_raw = || {
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "key", crdt_db::raw_test_key())
            .unwrap();
        conn
    };
    // Every value and its row clock stay. Opening fills the clocks of columns the fixture's
    // metadata leaves out and signs again what does not verify, so those two columns change.
    let changed = [COLUMN_HLCS, COLUMN_SIGS];
    let before = {
        let mut conn = open_raw();
        run_migrations(&mut conn, &source_up_to(LAST_INLINE)).unwrap();
        fill(&conn);
        contents(&conn, &changed)
    };

    drop(crdt_db::open(&scratch.0));

    let conn = open_raw();
    assert_eq!(contents(&conn, &changed), with_added_columns(before));
    for table in crdt::synced_tables() {
        let triggers: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master \
                 WHERE type = 'trigger' AND tbl_name = ?1 AND name LIKE 'z\\_dirty\\_%' ESCAPE '\\'",
                [&table],
                |row| row.get(0),
            )
            .unwrap();
        assert!(triggers > 0, "{table} has its haex-crdt triggers");
    }
}

/// A suggestion stored before 0013 names no output. It stays as it is.
#[test]
fn a_suggested_disagreement_keeps_its_content_without_an_output() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&mut conn, &source_up_to(12)).unwrap();
    conn.pragma_update(None, "foreign_keys", false).unwrap();
    let ids = [1, 2, 3].map(|n| Uuid::from_u128(n).to_string());
    conn.execute(
        "INSERT INTO disagreement (id, claim_a, claim_b, reason, explanation, certainty, detector,
                                   detected_at)
         VALUES (?1, ?2, ?3, 'suggested', 'Zwei Massen.', 'possible', 'candidate_model',
                 '2026-12-01T00:00:00Z')",
        &ids.each_ref().map(|id| id as &dyn rusqlite::ToSql)[..],
    )
    .unwrap();
    let mut expected = rows(&conn, "disagreement", &[]);
    expected[0].insert("model_record_id".to_owned(), format!("{:?}", Value::Null));

    run_migrations(&mut conn, &source_up_to(u32::MAX)).unwrap();

    assert_eq!(rows(&conn, "disagreement", &[]), expected);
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
        (
            "0008_triggers_allow_sync.sql",
            "22aaf0fc822694f165d99330bba4482f9a3f1e74b671f4a46dea1387c285bec9",
        ),
        (
            "0009_free_text_position.sql",
            "2a2afb803a59c5ad0b1d3537c15d37ef5f96d09e2b1c28d838a33c085908e19d",
        ),
        (
            "0010_disagreements.sql",
            "d7ab022786790386b62ca0df6860ca409459f8d76dbad3d977249802c7f9e234",
        ),
        (
            "0011_model_records.sql",
            "a5b53b58148d1828215affb54c37cd93518fc5ef64943ad5569e6574c86856a4",
        ),
        (
            "0012_model_record_removal.sql",
            "ed359411ee7129809d1cea245ca33cadd5c0d3a676354a0ea7041a5d2a0281cb",
        ),
        (
            "0013_disagreement_model_record.sql",
            "52edfbef702a18394be0ffc8bc03df11d4bf8ef62fd070daf337582455e1e2ec",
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
