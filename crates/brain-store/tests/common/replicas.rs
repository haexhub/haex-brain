//! Two devices that share one brain, and the sync between them as the vault runs it.

#![allow(dead_code)]

use haex_crdt::ScanFilters;

use super::crdt::synced_tables;
use super::{TestDb, DEVICE, OTHER_DEVICE};

pub fn replica(name: &str) -> TestDb {
    TestDb::with_devices(name, &[DEVICE, OTHER_DEVICE])
}

/// haex-crdt's own table of deletes, which is synchronised like a table of brain.
const DELETED_ROWS: &str = "haex_deleted_rows";

/// Sends every change `from` made to `to`, deletes included, as the vault's sync does between two
/// devices.
pub fn sync(from: &TestDb, to: &TestDb) {
    let mut changes = Vec::new();
    for table in synced_tables().into_iter().chain([DELETED_ROWS.to_owned()]) {
        changes.extend(
            from.db
                .scan_table_for_local_changes(&table, None, ScanFilters::default())
                .unwrap(),
        );
    }
    let outcome = to
        .db
        .apply_remote_changes(changes)
        .unwrap_or_else(|error| panic!("the other device's rows apply: {error}"));
    assert!(
        outcome.report.applied > 0 || outcome.report.skipped_stale > 0,
        "{outcome:?}"
    );
}
