//! The full-copy tables as SQL (T063c, FR-096, FR-061): a full copy holds the bytes its version
//! was fingerprinted from and texts of that version's own extractions, never changes, and leaves
//! only through permanent removal once every file hash no other full copy holds is recorded.

mod common;

use common::{failure, plain_db, rows};
use rusqlite::Connection;

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_T: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

/// Two sources with a version each of the bytes `HASH_A`, and an extraction of each.
fn seeded() -> Connection {
    let conn = plain_db();
    for (source, version, extraction) in [("s1", "v1", "e1"), ("s2", "v2", "e2")] {
        conn.execute(
            "INSERT INTO source (id, origin_id, locator, kind, type, license_status, keep_full_copy)
             VALUES (?1, ?1, ?1, 'primary', 'pdf', 'unknown', 1)",
            [source],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO source_version (id, source_id, archive_hash, byte_size, retrieved_at,
                                         retrieved_from, acquired_on_device)
             VALUES (?1, ?2, ?3, 10, '2026-01-01T00:00:00Z', 'x', 'dev')",
            [version, source, HASH_A],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO source_extraction (id, source_version_id, text_hash, extractor_version,
                                            normalizer_version)
             VALUES (?1, ?2, ?3, 'pdf/1', 'quote-normalize/1')",
            [extraction, version, HASH_T],
        )
        .unwrap();
    }
    for hash in [HASH_A, HASH_B, HASH_T] {
        conn.execute("INSERT INTO blob (sha256, size) VALUES (?1, 10)", [hash])
            .unwrap();
    }
    conn
}

fn add_full_copy(conn: &Connection, version: &str, original: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO full_copy (id, source_version_id, original_blob, requested_at, made_on_device)
         VALUES (?1, ?1, ?2, '2026-01-02T00:00:00Z', 'dev')",
        [version, original],
    )
}

fn add_text(conn: &Connection, version: &str, extraction: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO full_copy_extraction (id, source_version_id, source_extraction_id, text_blob)
         VALUES (?1 || ?2, ?1, ?2, ?3)",
        [version, extraction, HASH_T],
    )
}

fn remove(conn: &Connection, version: &str) {
    conn.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason)
         VALUES (?1, 'source_version', '2026-02-01T00:00:00Z', 'license')",
        [version],
    )
    .unwrap();
}

fn record(conn: &Connection, version: &str, hash: &str) {
    conn.execute(
        "INSERT INTO removed_content_blob (id, removed_content_id, sha256) VALUES (?1 || ?2, ?1, ?2)",
        [version, hash],
    )
    .unwrap();
}

#[test]
fn a_full_copy_holds_the_fingerprinted_bytes_and_texts_of_its_own_extractions() {
    let conn = seeded();
    let error = add_full_copy(&conn, "v1", HASH_B).unwrap_err().to_string();
    assert!(error.contains("fingerprinted"), "{error}");
    assert!(add_full_copy(&conn, "v1", HASH_A).is_ok());
    assert!(
        add_full_copy(&conn, "v1", HASH_A).is_err(),
        "one full copy per version"
    );
    let error = add_text(&conn, "v1", "e2").unwrap_err().to_string();
    assert!(error.contains("another version"), "{error}");
    assert!(add_text(&conn, "v2", "e2").is_err(), "v2 has no full copy");
    add_text(&conn, "v1", "e1").unwrap();
    let unknown_blob = conn.execute(
        "INSERT INTO full_copy (id, source_version_id, original_blob, requested_at, made_on_device)
         VALUES ('v2', 'v2', ?1, 'x', 'dev')",
        ["dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"],
    );
    assert!(unknown_blob.is_err(), "a full-copy file has its blob row");
}

#[test]
fn a_full_copy_never_changes() {
    let conn = seeded();
    add_full_copy(&conn, "v1", HASH_A).unwrap();
    add_text(&conn, "v1", "e1").unwrap();
    for sql in [
        "UPDATE full_copy SET made_on_device = 'other'",
        "UPDATE full_copy SET requested_at = 'other'",
        "UPDATE full_copy_extraction SET text_blob = ?1",
    ] {
        let params: &[&dyn rusqlite::ToSql] = if sql.contains("?1") { &[&HASH_B] } else { &[] };
        assert!(failure(&conn, sql, params).contains("append-only"), "{sql}");
    }
}

#[test]
fn a_full_copy_cannot_be_deleted_before_its_hashes_are_recorded() {
    let conn = seeded();
    add_full_copy(&conn, "v1", HASH_A).unwrap();
    add_text(&conn, "v1", "e1").unwrap();
    let delete_text = "DELETE FROM full_copy_extraction WHERE source_version_id = 'v1'";
    let delete_copy = "DELETE FROM full_copy WHERE source_version_id = 'v1'";
    for delete in [delete_text, delete_copy] {
        let error = failure(&conn, delete, &[]);
        assert!(error.contains("full_copy"), "no removal record: {error}");
    }

    remove(&conn, "v1");
    let error = failure(&conn, delete_text, &[]);
    assert!(
        error.contains("hashes"),
        "the text file is not recorded: {error}"
    );
    record(&conn, "v1", HASH_T);
    conn.execute(delete_text, []).unwrap();
    let error = failure(&conn, delete_copy, &[]);
    assert!(
        error.contains("hashes"),
        "the original is not recorded: {error}"
    );
    record(&conn, "v1", HASH_A);
    conn.execute(delete_copy, []).unwrap();
    assert_eq!(
        rows(&conn, "blob"),
        3,
        "blob metadata stays: a hash and a size only"
    );
}

#[test]
fn a_hash_another_full_copy_still_holds_needs_no_record() {
    let conn = seeded();
    add_full_copy(&conn, "v1", HASH_A).unwrap();
    add_full_copy(&conn, "v2", HASH_A).unwrap();
    add_text(&conn, "v1", "e1").unwrap();
    add_text(&conn, "v2", "e2").unwrap();
    remove(&conn, "v1");
    conn.execute(
        "DELETE FROM full_copy_extraction WHERE source_version_id = 'v1'",
        [],
    )
    .unwrap();
    conn.execute("DELETE FROM full_copy WHERE source_version_id = 'v1'", [])
        .unwrap();
    assert_eq!(rows(&conn, "full_copy"), 1);
    assert_eq!(rows(&conn, "removed_content_blob"), 0);
}

#[test]
fn a_version_does_not_leave_while_its_full_copy_is_there() {
    let conn = seeded();
    add_full_copy(&conn, "v1", HASH_A).unwrap();
    remove(&conn, "v1");
    assert!(conn
        .execute("DELETE FROM source_version WHERE id = 'v1'", [])
        .is_err());
}

#[test]
fn a_repository_version_has_no_full_copy() {
    let conn = seeded();
    conn.execute_batch(&format!(
        "INSERT INTO source (id, origin_id, locator, kind, type, license_status, keep_full_copy)
         VALUES ('r1', 'r1', 'https://example.org/r.git', 'primary', 'repository', 'unknown', 1);
         INSERT INTO source_version (id, source_id, archive_hash, revision, retrieved_at,
                                     retrieved_from, acquired_on_device)
         VALUES ('vr', 'r1', '{HASH_B}', '0f1e', 't', 'x', 'dev');"
    ))
    .unwrap();
    let error = add_full_copy(&conn, "vr", HASH_B).unwrap_err().to_string();
    assert!(error.contains("repository"), "{error}");
}
