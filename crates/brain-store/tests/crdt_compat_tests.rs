//! The schema under haex-crdt (T141g): its insert trigger and its apply step write metadata
//! columns of synchronised rows in place, so an append-only trigger guards the domain columns
//! by name and lets those writes, and rewrites of the same values, pass.

mod common;

use std::collections::BTreeSet;

use common::crdt::{self, COLUMN_HLCS, COLUMN_SIGS, HLC};
use common::synced_rows::{self, ROWS};
use rusqlite::Connection;

/// Synchronised tables without any update rule: every column may change in place.
const UNGUARDED: &[&str] = &[
    "expert",
    "wiki",
    "page",
    "archive_location_report",
    "page_name",
    "page_trash",
];

/// The columns that change in place in a guarded table; every other column is immutable.
const MUTABLE: &[(&str, &[&str])] = &[
    (
        "claim",
        &[
            "status",
            "evidence_status",
            "kind",
            "fact_release",
            "recheck",
        ],
    ),
    // While haex-crdt applies another device's rows, as here; see `disagreement_repo_tests.rs` for
    // what holds locally.
    (
        "disagreement",
        &[
            "reason",
            "explanation",
            "certainty",
            "detector",
            "detected_at",
            "model_record_id",
        ],
    ),
    (
        "disagreement_settlement",
        &[
            "status",
            "decision",
            "decision_ref",
            "decision_reason",
            "at",
        ],
    ),
    (
        "proposal",
        &["stage", "check_results", "rejection_reason", "claim_id"],
    ),
    // Likewise; see `model_record_removal_tests.rs`.
    ("removed_content", &["removed_at", "reason"]),
    (
        "source",
        &[
            "license_status",
            "license_name",
            "license_allows_redistribution",
            "license_allows_quotation",
            "license_requires_attribution",
            "license_requires_share_alike",
            "license_text_ref",
            "keep_full_copy",
        ],
    ),
];

/// A store with haex-crdt's columns and insert trigger on every synchronised table, holding
/// the rows of [`ROWS`] written locally through haex-crdt, which stamps each with a row clock.
fn crdt_store() -> Connection {
    let conn = common::plain_db();
    crdt::install(&conn);
    let failures = synced_rows::insert_all(&conn, &[(HLC, "hlc-1")]);
    assert!(failures.is_empty(), "{failures:#?}");
    conn
}

/// The same store, its rows written by haex-crdt's apply step: triggers off, the metadata
/// written with the row.
fn applied_store() -> Connection {
    let conn = common::plain_db();
    crdt::install(&conn);
    crdt::disable_triggers(&conn);
    let metadata = [(HLC, "hlc-1"), (COLUMN_HLCS, "{}"), (COLUMN_SIGS, "{}")];
    let failures = synced_rows::insert_all(&conn, &metadata);
    assert!(failures.is_empty(), "{failures:#?}");
    conn
}

fn is_mutable(table: &str, column: &str) -> bool {
    UNGUARDED.contains(&table)
        || MUTABLE
            .iter()
            .any(|(t, columns)| *t == table && columns.contains(&column))
}

#[test]
fn every_synchronised_table_has_rows_and_no_other_table_does() {
    let tables: BTreeSet<String> = crdt::synced_tables().into_iter().collect();
    let covered: BTreeSet<String> = ROWS.iter().map(|(t, _, _)| t.to_string()).collect();
    assert_eq!(covered, tables);
    assert!(tables.contains("quote") && !tables.contains("blob_location_no_sync"));
}

#[test]
fn the_rows_are_valid_without_haex_crdt() {
    let conn = common::plain_db();
    let failures = synced_rows::insert_all(&conn, &[]);
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn a_valid_row_lands_in_every_synchronised_table_under_the_insert_trigger() {
    let conn = crdt_store();
    for table in crdt::synced_tables() {
        assert!(
            crdt::marked_dirty(&conn, &table),
            "the insert trigger of {table} ran to its end"
        );
    }
    let clock: String = conn
        .query_row(
            &format!("SELECT {COLUMN_HLCS} FROM quote_check"),
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(clock.contains("\"outcome\":\"hlc-1\""), "{clock}");
}

#[test]
fn changing_an_immutable_domain_column_still_aborts() {
    let conn = applied_store();
    let mut checked = 0;
    for table in crdt::synced_tables() {
        for column in crdt::domain_columns(&conn, &table) {
            if is_mutable(&table, &column) {
                continue;
            }
            let other = format!(
                "CASE typeof(\"{column}\") WHEN 'integer' THEN \"{column}\" + 1
                 WHEN 'null' THEN 'x' ELSE \"{column}\" || 'x' END"
            );
            let sql = format!(
                "UPDATE {table} SET \"{column}\" = {other}, {HLC} = 'hlc-2'
                 WHERE rowid = (SELECT min(rowid) FROM {table})"
            );
            let error = conn
                .execute(&sql, [])
                .expect_err(&format!("{table}.{column} is immutable"))
                .to_string();
            assert!(
                error.contains(&format!("{table}:")),
                "{table}.{column}: {error}"
            );
            checked += 1;
        }
    }
    assert!(checked > 100, "only {checked} columns were checked");
}

#[test]
fn an_apply_style_update_of_the_same_values_with_new_metadata_succeeds() {
    let conn = applied_store();
    for table in crdt::synced_tables() {
        let same: Vec<String> = crdt::domain_columns(&conn, &table)
            .iter()
            .map(|column| format!("\"{column}\" = \"{column}\""))
            .collect();
        let sql = format!(
            "UPDATE {table} SET {}, {COLUMN_HLCS} = '{{}}', {HLC} = 'hlc-2',
                                {COLUMN_SIGS} = '{{\"sig\":1}}'",
            same.join(", ")
        );
        let written = conn
            .execute(&sql, [])
            .unwrap_or_else(|error| panic!("{table}: {error}"));
        assert!(written >= 1, "{table}");
        let clocks: i64 = conn
            .query_row(
                &format!("SELECT count(*) FROM {table} WHERE {HLC} IS NOT 'hlc-2'"),
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(clocks, 0, "every row of {table} took the new metadata");
    }
}
