//! The page text tables as SQL (T155, FR-101, FR-107, FR-108, FR-061): a version and the rows
//! derived from it never change; permanent removal scrubs the text and deletes the derived rows
//! but keeps the version and its parents; references that may point at nothing have no foreign
//! key; the text bound is 256 KiB of bytes.

mod common;

use common::{failure, plain_db, rows, DEVICE};
use rusqlite::Connection;

/// A page `p1` with a version `v1` and one row in every table derived from it.
fn seeded() -> Connection {
    let conn = plain_db();
    conn.execute_batch(
        "CREATE TABLE haex_crdt_configs_no_sync (
            key TEXT PRIMARY KEY NOT NULL,
            type TEXT NOT NULL,
            value TEXT NOT NULL
         );
         INSERT INTO haex_crdt_configs_no_sync (key, type, value)
         VALUES ('triggers_enabled', 'system', '1');
         INSERT INTO expert (id, name, domain_description) VALUES ('e1', 'Physik', 'x');
         INSERT INTO wiki (id, expert_id) VALUES ('w1', 'e1');
         INSERT INTO page (id, origin_id, wiki_id, title, kind)
         VALUES ('p1', 'o1', 'w1', 'Pendel', 'concept');
         INSERT INTO page_version (id, page_id, text, size, author_kind, author_ref, reason, at)
         VALUES ('v1', 'p1', 'Ein Satz.', 9, 'user', 'me', 'edit', 't');
         INSERT INTO page_version_parent (id, version_id, parent_version_id)
         VALUES ('pa1', 'v1', 'v0');
         INSERT INTO page_version_link (id, version_id, to_page_id, heading, alias, embed)
         VALUES ('l1', 'v1', 'nowhere', '', '', 0);
         INSERT INTO page_version_claim_ref (id, version_id, claim_id, embed)
         VALUES ('c1', 'v1', 'no-claim', 0);
         INSERT INTO page_version_tag (id, version_id, tag) VALUES ('t1', 'v1', 'physik');
         INSERT INTO page_version_property (id, version_id, key, value, position)
         VALUES ('q1', 'v1', 'status', 'draft', 0);",
    )
    .unwrap();
    conn
}

fn mark_removed(conn: &Connection) {
    conn.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason)
         VALUES ('v1', 'page_version', 't', 'x')",
        [],
    )
    .unwrap();
}

const SCRUB: &str = "UPDATE page_version SET text = NULL, author_kind = 'code',
                     author_ref = 'removed', reason = 'removed' WHERE id = 'v1'";

#[test]
fn a_reference_to_a_missing_parent_page_claim_or_version_is_stored() {
    let conn = seeded();
    assert_eq!(rows(&conn, "page_version_parent"), 1);
    assert_eq!(rows(&conn, "page_version_link"), 1);
    assert_eq!(rows(&conn, "page_version_claim_ref"), 1);
}

#[test]
fn a_version_of_an_unknown_page_is_refused() {
    let conn = seeded();
    let message = failure(
        &conn,
        "INSERT INTO page_version (id, page_id, text, size, author_kind, author_ref, reason, at)
         VALUES ('v2', 'missing', 'x', 1, 'user', 'me', 'edit', 't')",
        &[],
    );
    assert!(message.contains("FOREIGN KEY"), "{message}");
}

#[test]
fn a_derived_row_of_an_unknown_version_is_refused() {
    let conn = seeded();
    let message = failure(
        &conn,
        "INSERT INTO page_version_tag (id, version_id, tag) VALUES ('t2', 'missing', 'x')",
        &[],
    );
    assert!(message.contains("FOREIGN KEY"), "{message}");
}

#[test]
fn the_text_is_at_most_256_kib_of_bytes() {
    let conn = seeded();
    let insert = "INSERT INTO page_version (id, page_id, text, size, author_kind, author_ref,
                                            reason, at)
                  VALUES (?1, 'p1', ?2, 1, 'user', 'me', 'edit', 't')";
    conn.execute(insert, ["at-limit", &"a".repeat(262_144)])
        .unwrap();
    // 131073 two-byte characters are 262146 bytes, though only 131073 characters.
    let message = failure(&conn, insert, &[&"over", &"ä".repeat(131_073)]);
    assert!(message.contains("CHECK"), "{message}");
    let message = failure(&conn, insert, &[&"over2", &"a".repeat(262_145)]);
    assert!(message.contains("CHECK"), "{message}");
}

#[test]
fn the_size_column_is_bounded_too() {
    let conn = seeded();
    let message = failure(
        &conn,
        "INSERT INTO page_version (id, page_id, text, size, author_kind, author_ref, reason, at)
         VALUES ('v2', 'p1', 'x', 262145, 'user', 'me', 'edit', 't')",
        &[],
    );
    assert!(message.contains("CHECK"), "{message}");
}

#[test]
fn an_author_kind_outside_the_three_is_refused() {
    let conn = seeded();
    let message = failure(
        &conn,
        "INSERT INTO page_version (id, page_id, text, size, author_kind, author_ref, reason, at)
         VALUES ('v2', 'p1', 'x', 1, 'agent', 'me', 'edit', 't')",
        &[],
    );
    assert!(message.contains("CHECK"), "{message}");
}

#[test]
fn a_version_never_changes_in_place() {
    let conn = seeded();
    for set in [
        "text = 'anders'",
        "page_id = 'p2'",
        "size = 1",
        "reason = 'x'",
        "at = 'u'",
    ] {
        let message = failure(
            &conn,
            &format!("UPDATE page_version SET {set} WHERE id = 'v1'"),
            &[],
        );
        assert!(
            message.contains("page_version: append-only"),
            "{set}: {message}"
        );
    }
    conn.execute(
        "UPDATE page_version SET text = 'Ein Satz.' WHERE id = 'v1'",
        [],
    )
    .expect("a same-value write is a no-op");
}

#[test]
fn a_version_is_scrubbed_only_after_its_removal_marker() {
    let conn = seeded();
    assert!(failure(&conn, SCRUB, &[]).contains("page_version: append-only"));
    mark_removed(&conn);
    conn.execute(SCRUB, []).unwrap();
    let text: Option<String> = conn
        .query_row("SELECT text FROM page_version WHERE id = 'v1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(text, None);
}

#[test]
fn a_removed_version_scrub_cannot_change_anything_else() {
    let conn = seeded();
    mark_removed(&conn);
    let message = failure(
        &conn,
        "UPDATE page_version SET text = NULL, author_kind = 'code', author_ref = 'removed',
                reason = 'removed', at = 'later' WHERE id = 'v1'",
        &[],
    );
    assert!(message.contains("page_version: append-only"), "{message}");
}

#[test]
fn a_version_and_its_parent_rows_are_never_deleted() {
    let conn = seeded();
    mark_removed(&conn);
    assert!(
        failure(&conn, "DELETE FROM page_version WHERE id = 'v1'", &[])
            .contains("page_version: append-only")
    );
    assert!(failure(
        &conn,
        "DELETE FROM page_version_parent WHERE id = 'pa1'",
        &[]
    )
    .contains("page_version_parent: append-only"));
}

#[test]
fn a_parent_row_never_changes() {
    let conn = seeded();
    let message = failure(
        &conn,
        "UPDATE page_version_parent SET parent_version_id = 'v9' WHERE id = 'pa1'",
        &[],
    );
    assert!(
        message.contains("page_version_parent: append-only"),
        "{message}"
    );
}

const DERIVED: [(&str, &str, &str); 4] = [
    ("page_version_link", "l1", "heading = 'x'"),
    ("page_version_claim_ref", "c1", "embed = 1"),
    ("page_version_tag", "t1", "tag = 'anders'"),
    ("page_version_property", "q1", "value = 'final'"),
];

#[test]
fn a_derived_row_never_changes_in_place() {
    let conn = seeded();
    for (table, id, set) in DERIVED {
        let message = failure(
            &conn,
            &format!("UPDATE {table} SET {set} WHERE id = '{id}'"),
            &[],
        );
        assert!(
            message.contains(&format!("{table}: append-only")),
            "{table}: {message}"
        );
    }
}

#[test]
fn a_derived_row_is_deleted_only_with_its_removed_version() {
    let conn = seeded();
    for (table, id, _) in DERIVED {
        let message = failure(
            &conn,
            &format!("DELETE FROM {table} WHERE id = '{id}'"),
            &[],
        );
        assert!(
            message.contains(&format!("{table}: append-only")),
            "{table}: {message}"
        );
    }
    mark_removed(&conn);
    for (table, id, _) in DERIVED {
        conn.execute(&format!("DELETE FROM {table} WHERE id = '{id}'"), [])
            .unwrap();
        assert_eq!(rows(&conn, table), 0, "{table}");
    }
}

#[test]
fn remote_delete_propagation_can_remove_derived_rows_before_the_marker_arrives() {
    let conn = seeded();
    conn.execute(
        "UPDATE haex_crdt_configs_no_sync SET value = '0' WHERE key = 'triggers_enabled'",
        [],
    )
    .unwrap();

    for table in [
        "page_version_link",
        "page_version_claim_ref",
        "page_version_tag",
        "page_version_property",
    ] {
        conn.execute(&format!("DELETE FROM {table}"), []).unwrap();
    }

    assert_eq!(rows(&conn, "page_version_link"), 0);
    assert_eq!(rows(&conn, "page_version_claim_ref"), 0);
    assert_eq!(rows(&conn, "page_version_tag"), 0);
    assert_eq!(rows(&conn, "page_version_property"), 0);
}

#[test]
fn the_same_row_cannot_be_written_twice_for_one_version() {
    let conn = seeded();
    for (table, sql) in [
        (
            "page_version_parent",
            "INSERT INTO page_version_parent VALUES ('pa2', 'v1', 'v0')",
        ),
        (
            "page_version_link",
            "INSERT INTO page_version_link VALUES ('l2', 'v1', 'nowhere', '', '', 0)",
        ),
        (
            "page_version_claim_ref",
            "INSERT INTO page_version_claim_ref VALUES ('c2', 'v1', 'no-claim', 0)",
        ),
        (
            "page_version_tag",
            "INSERT INTO page_version_tag VALUES ('t2', 'v1', 'physik')",
        ),
        (
            "page_version_property",
            "INSERT INTO page_version_property VALUES ('q2', 'v1', 'status', 'x', 0)",
        ),
    ] {
        assert!(failure(&conn, sql, &[]).contains("UNIQUE"), "{table}");
    }
}

#[test]
fn a_tag_a_key_and_a_position_have_rules() {
    let conn = seeded();
    assert!(failure(
        &conn,
        "INSERT INTO page_version_tag VALUES ('t2', 'v1', '')",
        &[]
    )
    .contains("CHECK"));
    assert!(failure(
        &conn,
        "INSERT INTO page_version_property VALUES ('q2', 'v1', '', 'x', 0)",
        &[]
    )
    .contains("CHECK"));
    assert!(failure(
        &conn,
        "INSERT INTO page_version_property VALUES ('q2', 'v1', 'k', 'x', -1)",
        &[]
    )
    .contains("CHECK"));
    assert!(failure(
        &conn,
        "INSERT INTO page_version_link VALUES ('l2', 'v1', 'x', '', '', 2)",
        &[]
    )
    .contains("CHECK"));
}

#[test]
fn the_prose_index_is_device_local_and_holds_page_text() {
    let conn = seeded();
    conn.execute(
        "INSERT INTO page_fts_no_sync (page_id, vault_device_uuid, text) VALUES ('p1', ?1, 'Pendel schwingt')",
        [DEVICE],
    )
    .unwrap();
    let hit: String = conn
        .query_row(
            "SELECT page_id FROM page_fts_no_sync WHERE page_fts_no_sync MATCH 'pendel'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hit, "p1");
}
