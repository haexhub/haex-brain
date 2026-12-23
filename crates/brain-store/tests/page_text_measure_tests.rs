//! Measurement of whole-text page versions (T173, research R18, FR-108): the size of the version
//! rows and the bytes a second device receives when one page is edited many times, and when its
//! text is as long as the bound allows. It asserts nothing about the numbers; it prints them.
//!
//! Run: `cargo test -p brain-store --test page_text_measure_tests -- --ignored --nocapture`

mod common;

use std::time::Instant;

use brain_core::page_text::MAX_TEXT_BYTES;
use common::crdt::synced_tables;
use common::fixtures::*;
use common::page_versions::save;
use common::{TestDb, DEVICE, OTHER_DEVICE};
use haex_crdt::ScanFilters;

const LINE: &str = "Das Fadenpendel schwingt, solange die Reibung klein bleibt, mit einer Periode, die nur von Laenge und Fallbeschleunigung abhaengt.";

/// The text of revision `n`: a metadata block, two links, a tag, and `lines` lines of prose of which
/// one carries the revision, so every edit changes a little and keeps the size.
fn text(lines: usize, n: usize) -> String {
    let mut text = String::from(
        "---\ntype: Notiz\nstatus: entwurf\naliases: [Pendel, Schwinger]\n---\n\
         Siehe [[Pendel#Periode|die Periode]] und [[SI-Einheiten]] #physik/mechanik.\n\n",
    );
    for line in 0..lines {
        if line == n % lines {
            text.push_str(&format!("{LINE} Stand {n}.\n\n"));
        } else {
            text.push_str(LINE);
            text.push_str("\n\n");
        }
    }
    text
}

/// What a second device receives for everything `from` wrote: the number of column changes and the
/// bytes of their JSON form (before any signature, framing or compression of the transport).
fn payload(from: &TestDb) -> (usize, usize) {
    let mut changes = Vec::new();
    for table in synced_tables() {
        changes.extend(
            from.db
                .scan_table_for_local_changes(&table, None, ScanFilters::default())
                .unwrap(),
        );
    }
    (changes.len(), serde_json::to_vec(&changes).unwrap().len())
}

fn stored_text_bytes(test: &TestDb) -> i64 {
    test.row("SELECT sum(length(text)) FROM page_version", &[], |row| {
        row.get(0)
    })
}

fn measure(label: &str, lines: usize, edits: usize) {
    let a = TestDb::with_devices("measure-a", &[DEVICE, OTHER_DEVICE]);
    seed_wiki(&a);
    let page = page_id(PAGE);
    let started = Instant::now();
    let mut before_last = (0, 0);
    for n in 1..=edits {
        if n == edits {
            before_last = payload(&a);
        }
        let parents: &[u128] = if n == 1 { &[] } else { &[(n - 1) as u128] };
        save(&a, page, n as u128, parents, &text(lines, n)).unwrap();
    }
    let written = started.elapsed();
    let (changes, bytes) = payload(&a);
    let size = text(lines, 1).len();
    println!("== {label}: {edits} versions of {} KiB", size / 1024);
    println!("   writing took {written:?}");
    println!(
        "   version texts {} KiB; rows: version {}, link {}, tag {}, property {}",
        stored_text_bytes(&a) / 1024,
        a.rows("page_version"),
        a.rows("page_version_link"),
        a.rows("page_version_tag"),
        a.rows("page_version_property"),
    );
    println!(
        "   to a second device: {changes} column changes, {} KiB as JSON ({:.1}x the texts)",
        bytes / 1024,
        bytes as f64 / stored_text_bytes(&a) as f64,
    );
    println!(
        "   the last edit alone: {} column changes, {} KiB",
        changes - before_last.0,
        (bytes - before_last.1) / 1024,
    );
}

#[test]
#[ignore = "measurement (T173); prints numbers, run with --ignored --nocapture"]
fn a_page_of_a_few_kib_edited_many_times() {
    measure("normal page", 80, 300);
}

#[test]
#[ignore = "measurement (T173); prints numbers, run with --ignored --nocapture"]
fn a_page_at_the_text_bound_edited_a_few_times() {
    let lines = (MAX_TEXT_BYTES - 400) / (LINE.len() + 2);
    measure("page at the bound", lines, 20);
}
