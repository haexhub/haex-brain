//! The source tables as SQL: a source version is a fingerprint that holds no content, its
//! extractions are append-only identities of their own, history is append-only, the license
//! columns round-trip a known or unknown status, and a version leaves only through permanent
//! removal (T030, T047, T063c, FR-006, FR-007, FR-061). Full copies: `full_copy_schema_tests`.

mod common;

use common::{count, failure, plain_db, rows, DEVICE, UNKNOWN_DEVICE};
use rusqlite::Connection;

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_T: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn add_source(conn: &Connection, id: &str, locator: &str, ty: &str) {
    conn.execute(
        "INSERT INTO source (id, origin_id, locator, kind, type, publisher_id, license_status, license_text_ref)
         VALUES (?1, ?1, ?2, 'primary', ?3, NULL, 'unknown', NULL)",
        [id, locator, ty],
    )
    .unwrap();
}

fn add_blob(conn: &Connection, hash: &str) {
    conn.execute(
        "INSERT OR IGNORE INTO blob (sha256, size) VALUES (?1, 10)",
        [hash],
    )
    .unwrap();
}

const ADD_VERSION: &str = "INSERT INTO source_version (id, source_id, archive_hash, byte_size,
        content_type, retrieved_at, retrieved_from, acquired_on_device, revision, page_count)
     VALUES (?1, ?2, ?3, ?4, ?5, '2026-01-01T00:00:00Z', 'file:notes.txt', 'dev', ?6, NULL)";

fn add_version(conn: &Connection, id: &str, source: &str, hash: &str) {
    conn.execute(
        ADD_VERSION,
        rusqlite::params![
            id,
            source,
            hash,
            10,
            "text/plain; charset=utf-8",
            None::<String>
        ],
    )
    .unwrap();
}

const ADD_EXTRACTION: &str = "INSERT INTO source_extraction (id, source_version_id, path,
        text_hash, extractor_version, normalizer_version)
     VALUES (?1, ?2, ?3, ?4, ?5, 'quote-normalize/1')";

fn seeded() -> Connection {
    let conn = plain_db();
    add_source(&conn, "s1", "file:notes.txt", "text_file");
    add_source(&conn, "s2", "file:copy.txt", "text_file");
    add_source(&conn, "r1", "https://example.org/repo.git", "repository");
    conn
}

fn remove(conn: &Connection, version: &str) {
    conn.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason)
         VALUES (?1, 'source_version', '2026-02-01T00:00:00Z', 'license')",
        [version],
    )
    .unwrap();
}

// ---- a version is a fingerprint ----

#[test]
fn a_source_version_row_holds_no_content() {
    let conn = plain_db();
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('source_version') ORDER BY cid")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        columns,
        [
            "id",
            "source_id",
            "archive_hash",
            "byte_size",
            "content_type",
            "retrieved_at",
            "retrieved_from",
            "acquired_on_device",
            "revision",
            "page_count"
        ]
    );
    let seeded = seeded();
    add_version(&seeded, "v1", "s1", HASH_A);
    assert_eq!(rows(&seeded, "blob"), 0, "a fingerprint names no file");
}

#[test]
fn the_content_type_is_stored_as_fetched() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A);
    let stored: String = conn
        .query_row(
            "SELECT content_type FROM source_version WHERE id = 'v1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, "text/plain; charset=utf-8");
    let blank = conn.execute(
        ADD_VERSION,
        rusqlite::params!["v2", "s1", HASH_B, 1, " ", None::<String>],
    );
    assert!(blank.is_err(), "a content type is absent or named");
}

#[test]
fn identical_bytes_from_two_sources_are_two_versions() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A);
    add_version(&conn, "v2", "s2", HASH_A);
    assert_eq!(rows(&conn, "source_version"), 2);
}

#[test]
fn a_source_has_one_version_per_archive_hash_and_keeps_the_earlier_ones() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A);
    add_version(&conn, "v2", "s1", HASH_B);
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM source_version WHERE source_id = 's1'",
            &[]
        ),
        2
    );
    let duplicate = conn.execute(
        ADD_VERSION,
        rusqlite::params!["v3", "s1", HASH_A, 1, None::<String>, None::<String>],
    );
    assert!(duplicate.is_err());
}

#[test]
fn a_version_needs_its_source_a_size_and_for_a_repository_its_revision() {
    let conn = seeded();
    let add = |id: &str, source: &str, size: Option<i64>, revision: Option<&str>| {
        conn.execute(
            ADD_VERSION,
            rusqlite::params![id, source, HASH_A, size, None::<String>, revision],
        )
    };
    assert!(add("v1", "missing", Some(1), None).is_err());
    let error = add("v1", "s1", None, None).unwrap_err().to_string();
    assert!(error.contains("byte size"), "{error}");
    let error = add("v1", "r1", None, None).unwrap_err().to_string();
    assert!(error.contains("revision"), "{error}");
    add(
        "v1",
        "r1",
        None,
        Some("0f1e2d3c4b5a69788796a5b4c3d2e1f001122334"),
    )
    .unwrap();
    add("v2", "s1", Some(0), None).unwrap();
}

#[test]
fn a_hash_is_64_lowercase_hex_digits() {
    let conn = seeded();
    for bad in ["short", &HASH_A.to_uppercase()] {
        assert!(conn
            .execute("INSERT INTO blob (sha256, size) VALUES (?1, 1)", [bad])
            .is_err());
        let version = conn.execute(
            ADD_VERSION,
            rusqlite::params!["v", "s1", bad, 1, None::<String>, None::<String>],
        );
        assert!(version.is_err(), "{bad}");
    }
    add_version(&conn, "v1", "s1", HASH_A);
    let extraction = conn.execute(
        ADD_EXTRACTION,
        rusqlite::params!["e1", "v1", None::<String>, "x", "t/1"],
    );
    assert!(extraction.is_err());
}

// ---- append-only ----

#[test]
fn a_source_version_never_changes_and_is_never_deleted_routinely() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A);
    for (column, value) in [
        ("archive_hash", HASH_B),
        ("byte_size", "11"),
        ("content_type", "text/html"),
        ("retrieved_at", "other"),
        ("retrieved_from", "other"),
        ("acquired_on_device", "other"),
        ("revision", "other"),
        ("page_count", "2"),
        ("source_id", "s2"),
    ] {
        let error = failure(
            &conn,
            &format!("UPDATE source_version SET {column} = ?1 WHERE id = 'v1'"),
            &[&value],
        );
        assert!(error.contains("append-only"), "{column}: {error}");
    }
    let error = failure(&conn, "DELETE FROM source_version WHERE id = 'v1'", &[]);
    assert!(error.contains("source_version"), "{error}");
}

#[test]
fn a_blob_row_is_never_changed_or_deleted() {
    let conn = plain_db();
    add_blob(&conn, HASH_A);
    assert!(conn.execute("UPDATE blob SET size = 99", []).is_err());
    assert!(conn.execute("DELETE FROM blob", []).is_err());
}

#[test]
fn a_version_without_a_full_copy_leaves_after_its_removal_record_alone() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A);
    let delete = "DELETE FROM source_version WHERE id = 'v1'";
    assert!(failure(&conn, delete, &[]).contains("source_version"));
    remove(&conn, "v1");
    conn.execute(delete, []).unwrap();
    assert_eq!(rows(&conn, "removed_content_blob"), 0, "no file, no hash");
}

// ---- extractions ----

#[test]
fn re_extractions_of_one_version_are_distinct_extractions() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A);
    for (id, extractor) in [("e1", "pdf-extract/0.9"), ("e2", "pdf-extract/0.10")] {
        conn.execute(
            ADD_EXTRACTION,
            rusqlite::params![id, "v1", None::<String>, HASH_T, extractor],
        )
        .unwrap();
    }
    assert_eq!(rows(&conn, "source_extraction"), 2);
    let again = conn.execute(
        ADD_EXTRACTION,
        rusqlite::params!["e1", "v1", None::<String>, HASH_T, "x/1"],
    );
    assert!(again.is_err(), "an extraction identity is never reused");
}

#[test]
fn only_a_repository_extraction_names_a_file() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A);
    conn.execute(
        ADD_VERSION,
        rusqlite::params!["r", "r1", HASH_B, None::<i64>, None::<String>, "0f1e"],
    )
    .unwrap();
    let add = |id: &str, version: &str, path: Option<&str>| {
        conn.execute(
            ADD_EXTRACTION,
            rusqlite::params![id, version, path, HASH_T, "t/1"],
        )
    };
    assert!(add("e1", "v1", Some("src/lib.rs")).is_err());
    assert!(add("e2", "r", None).is_err());
    assert!(add("e3", "r", Some("")).is_err());
    add("e4", "v1", None).unwrap();
    add("e5", "r", Some("src/lib.rs")).unwrap();
    add("e6", "r", Some("src/main.rs")).unwrap();
}

#[test]
fn an_extraction_never_changes_and_leaves_only_with_its_removed_version() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A);
    conn.execute(
        ADD_EXTRACTION,
        rusqlite::params!["e1", "v1", None::<String>, HASH_T, "t/1"],
    )
    .unwrap();
    for (column, value) in [
        ("id", "e9"),
        ("source_version_id", "v2"),
        ("path", "a.rs"),
        ("text_hash", HASH_B),
        ("extractor_version", "t/2"),
        ("normalizer_version", "n/2"),
    ] {
        let error = failure(
            &conn,
            &format!("UPDATE source_extraction SET {column} = ?1"),
            &[&value],
        );
        assert!(error.contains("append-only"), "{column}: {error}");
    }
    let delete = "DELETE FROM source_extraction WHERE id = 'e1'";
    assert!(failure(&conn, delete, &[]).contains("source_extraction"));
    remove(&conn, "v1");
    conn.execute(delete, []).unwrap();
}

#[test]
fn the_full_copy_request_changes_but_not_the_identity() {
    let conn = seeded();
    conn.execute("UPDATE source SET keep_full_copy = 1 WHERE id = 's1'", [])
        .unwrap();
    assert!(conn
        .execute("UPDATE source SET keep_full_copy = 2 WHERE id = 's1'", [])
        .is_err());
}

#[test]
fn source_identity_is_fixed_but_the_license_can_be_established_later() {
    let conn = seeded();
    for column in ["locator", "kind", "type", "origin_id"] {
        let value = match column {
            "kind" => "secondary",
            "type" => "web",
            _ => "other",
        };
        assert!(
            conn.execute(
                &format!("UPDATE source SET {column} = ?1 WHERE id = 's1'"),
                [value]
            )
            .is_err(),
            "{column}"
        );
    }
    conn.execute(
        "UPDATE source SET license_status = 'known', license_name = 'CC-BY-4.0',
                license_allows_redistribution = 1, license_allows_quotation = 1,
                license_requires_attribution = 1, license_requires_share_alike = 0
         WHERE id = 's1'",
        [],
    )
    .unwrap();
    assert!(conn
        .execute("DELETE FROM source WHERE id = 's1'", [])
        .is_err());
}

#[test]
fn a_license_is_either_known_with_all_its_terms_or_unknown_with_none() {
    let conn = seeded();
    for sql in [
        "UPDATE source SET license_status = 'known' WHERE id = 's1'",
        "UPDATE source SET license_name = 'MIT' WHERE id = 's1'",
        "UPDATE source SET license_status = 'assumed' WHERE id = 's1'",
    ] {
        assert!(conn.execute(sql, []).is_err(), "{sql}");
    }
}

#[test]
fn a_source_kind_and_type_are_checked() {
    let conn = plain_db();
    let insert = "INSERT INTO source (id, origin_id, locator, kind, type, license_status) VALUES ('s', 's', 'l', ?1, ?2, 'unknown')";
    assert!(conn.execute(insert, ["tertiary", "web"]).is_err());
    assert!(conn.execute(insert, ["primary", "video"]).is_err());
    for ty in ["web", "text_file", "pdf", "repository"] {
        conn.execute(
            "INSERT INTO source (id, origin_id, locator, kind, type, license_status) VALUES (?1, ?1, ?1, 'secondary', ?1, 'unknown')",
            [ty],
        )
        .unwrap();
    }
}

// ---- credibility and relies_on ----

#[test]
fn ratings_are_a_history_that_keeps_every_entry() {
    let conn = seeded();
    let insert =
        "INSERT INTO credibility_rating (id, source_id, level, reasons, set_by, rule_id, at)
                  VALUES (?1, 's1', ?2, '[\"why\"]', ?3, ?4, ?5)";
    conn.execute(
        insert,
        rusqlite::params!["c1", "unrated", "rule", "unrated", "2026-01-01T00:00:00Z"],
    )
    .unwrap();
    conn.execute(
        insert,
        rusqlite::params!["c2", "high", "user", None::<String>, "2026-01-02T00:00:00Z"],
    )
    .unwrap();
    assert_eq!(rows(&conn, "credibility_rating"), 2);
    assert!(conn
        .execute("UPDATE credibility_rating SET level = 'low'", [])
        .is_err());
    assert!(conn.execute("DELETE FROM credibility_rating", []).is_err());
    assert!(conn
        .execute(
            insert,
            rusqlite::params![
                "c3",
                "excellent",
                "user",
                None::<String>,
                "2026-01-03T00:00:00Z"
            ]
        )
        .is_err());
    assert!(
        conn.execute(
            insert,
            rusqlite::params!["c4", "low", "rule", None::<String>, "2026-01-03T00:00:00Z"]
        )
        .is_err(),
        "a rule rating names its rule"
    );
    assert!(
        conn.execute(
            insert,
            rusqlite::params!["c5", "low", "user", "rule-1", "2026-01-03T00:00:00Z"]
        )
        .is_err(),
        "a user rating names no rule"
    );
}

#[test]
fn a_source_relies_on_another_but_not_on_itself() {
    let conn = seeded();
    conn.execute(
        "INSERT INTO relies_on (id, source_id, primary_source_id) VALUES ('r1', 's2', 's1')",
        [],
    )
    .unwrap();
    assert!(conn
        .execute(
            "INSERT INTO relies_on (id, source_id, primary_source_id) VALUES ('r2', 's1', 's1')",
            []
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO relies_on (id, source_id, primary_source_id) VALUES ('r3', 's1', 'zz')",
            []
        )
        .is_err());
    assert!(conn.execute("DELETE FROM relies_on", []).is_err());
}

// ---- device-local location and the synchronised report ----

#[test]
fn a_location_is_device_local_and_a_report_names_a_known_device() {
    let conn = seeded();
    add_blob(&conn, HASH_A);
    let location = "INSERT INTO blob_location_no_sync (sha256, vault_device_uuid, path_under_brain_folder, present)
                    VALUES (?1, ?2, ?3, 1)";
    conn.execute(location, [HASH_A, DEVICE, "aa/aaaa"]).unwrap();
    assert!(conn
        .execute(location, [HASH_A, UNKNOWN_DEVICE, "aa/aaaa"])
        .is_err());
    for path in ["/etc/passwd", "../escape", "a/../b"] {
        assert!(
            conn.execute(location, [HASH_A, common::OTHER_DEVICE, path])
                .is_err(),
            "{path}"
        );
    }

    let report = "INSERT INTO archive_location_report (id, sha256, vault_device_uuid, present, checked_at) VALUES (?1 || ?2, ?1, ?2, 1, '2026-01-01T00:00:00Z')";
    conn.execute(report, [HASH_A, DEVICE]).unwrap();
    assert!(conn.execute(report, [HASH_A, UNKNOWN_DEVICE]).is_err());
    conn.execute(
        "UPDATE archive_location_report SET present = 0, checked_at = '2026-02-01T00:00:00Z'",
        [],
    )
    .unwrap();
}
