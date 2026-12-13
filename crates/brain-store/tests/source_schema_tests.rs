//! The source tables as SQL: source versions share blob rows, history is append-only, the
//! license columns round-trip a known or unknown status, and a version can only leave through
//! permanent removal with its hashes recorded first (T030, T047, FR-007, FR-061).

mod common;

use common::{count, db, failure, rows, DEVICE, UNKNOWN_DEVICE};
use rusqlite::Connection;

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_T: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn add_source(conn: &Connection, id: &str, locator: &str) {
    conn.execute(
        "INSERT INTO source (id, origin_id, locator, kind, type, publisher_id, license_status, license_text_ref)
         VALUES (?1, ?1, ?2, 'primary', 'text_file', NULL, 'unknown', NULL)",
        [id, locator],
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

fn add_version(conn: &Connection, id: &str, source: &str, hash: &str, text: Option<&str>) {
    add_blob(conn, hash);
    if let Some(text) = text {
        add_blob(conn, text);
    }
    conn.execute(
        "INSERT INTO source_version (id, source_id, archive_hash, retrieved_at, retrieved_from,
                                     acquired_on_device, revision, original_blob, text_blob, extractor_version)
         VALUES (?1, ?2, ?3, '2026-01-01T00:00:00Z', 'file:notes.txt', 'dev', NULL, ?3, ?4, NULL)",
        rusqlite::params![id, source, hash, text],
    )
    .unwrap();
}

fn seeded() -> Connection {
    let conn = db();
    add_source(&conn, "s1", "file:notes.txt");
    add_source(&conn, "s2", "file:copy.txt");
    conn
}

// ---- identical bytes, distinct versions, one blob ----

#[test]
fn identical_bytes_from_two_sources_are_two_versions_sharing_one_blob_row() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A, None);
    add_version(&conn, "v2", "s2", HASH_A, None);
    assert_eq!(rows(&conn, "source_version"), 2);
    assert_eq!(rows(&conn, "blob"), 1);
}

#[test]
fn a_source_has_one_version_per_archived_hash_and_keeps_the_earlier_ones() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A, None);
    add_version(&conn, "v2", "s1", HASH_B, None);
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM source_version WHERE source_id = 's1'",
            &[]
        ),
        2
    );
    let duplicate = conn.execute(
        "INSERT INTO source_version (id, source_id, archive_hash, retrieved_at, retrieved_from,
                                     acquired_on_device, original_blob)
         VALUES ('v3', 's1', ?1, '2026-01-02T00:00:00Z', 'x', 'dev', ?1)",
        [HASH_A],
    );
    assert!(duplicate.is_err());
}

#[test]
fn a_version_needs_its_source_and_its_blobs() {
    let conn = seeded();
    let insert =
        "INSERT INTO source_version (id, source_id, archive_hash, retrieved_at, retrieved_from,
                                              acquired_on_device, original_blob)
                  VALUES ('v1', ?1, ?2, '2026-01-01T00:00:00Z', 'x', 'dev', ?2)";
    assert!(conn.execute(insert, ["missing", HASH_A]).is_err());
    assert!(
        conn.execute(insert, ["s1", HASH_A]).is_err(),
        "no blob row yet"
    );
}

#[test]
fn a_hash_is_64_lowercase_hex_digits() {
    let conn = db();
    for bad in ["short", &HASH_A.to_uppercase()] {
        assert!(conn
            .execute("INSERT INTO blob (sha256, size) VALUES (?1, 1)", [bad])
            .is_err());
    }
}

// ---- append-only ----

#[test]
fn a_source_version_never_changes_and_is_never_deleted_routinely() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A, None);
    for column in [
        "archive_hash",
        "retrieved_at",
        "retrieved_from",
        "acquired_on_device",
        "source_id",
    ] {
        let value = match column {
            "archive_hash" => HASH_B,
            "source_id" => "s2",
            _ => "other",
        };
        if column == "archive_hash" {
            add_blob(&conn, HASH_B);
        }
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
    let conn = db();
    add_blob(&conn, HASH_A);
    assert!(conn.execute("UPDATE blob SET size = 99", []).is_err());
    assert!(conn.execute("DELETE FROM blob", []).is_err());
}

#[test]
fn a_removed_version_can_only_leave_after_its_hashes_are_recorded() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A, Some(HASH_T));
    let delete = "DELETE FROM source_version WHERE id = 'v1'";
    let error = failure(&conn, delete, &[]);
    assert!(
        error.contains("source_version"),
        "no removal record: {error}"
    );

    conn.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason) VALUES ('v1', 'source_version', '2026-02-01T00:00:00Z', 'license')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO removed_content_blob (removed_content_id, sha256) VALUES ('v1', ?1)",
        [HASH_A],
    )
    .unwrap();
    let error = failure(&conn, delete, &[]);
    assert!(
        error.contains("hashes"),
        "the text blob is not recorded yet: {error}"
    );

    conn.execute(
        "INSERT INTO removed_content_blob (removed_content_id, sha256) VALUES ('v1', ?1)",
        [HASH_T],
    )
    .unwrap();
    conn.execute(delete, []).unwrap();
    assert_eq!(rows(&conn, "source_version"), 0);
    assert_eq!(
        rows(&conn, "blob"),
        2,
        "blob metadata stays, it holds a hash and a size only"
    );
}

#[test]
fn a_hash_another_version_still_holds_needs_no_record() {
    let conn = seeded();
    add_version(&conn, "v1", "s1", HASH_A, None);
    add_version(&conn, "v2", "s2", HASH_A, None);
    conn.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason) VALUES ('v1', 'source_version', '2026-02-01T00:00:00Z', 'license')",
        [],
    )
    .unwrap();
    conn.execute("DELETE FROM source_version WHERE id = 'v1'", [])
        .unwrap();
    assert_eq!(rows(&conn, "source_version"), 1);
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
    let conn = db();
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
        "INSERT INTO relies_on (source_id, primary_source_id) VALUES ('s2', 's1')",
        [],
    )
    .unwrap();
    assert!(conn
        .execute(
            "INSERT INTO relies_on (source_id, primary_source_id) VALUES ('s1', 's1')",
            []
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO relies_on (source_id, primary_source_id) VALUES ('s1', 'zz')",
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

    let report = "INSERT INTO archive_location_report (sha256, vault_device_uuid, present, checked_at) VALUES (?1, ?2, 1, '2026-01-01T00:00:00Z')";
    conn.execute(report, [HASH_A, DEVICE]).unwrap();
    assert!(conn.execute(report, [HASH_A, UNKNOWN_DEVICE]).is_err());
    conn.execute(
        "UPDATE archive_location_report SET present = 0, checked_at = '2026-02-01T00:00:00Z'",
        [],
    )
    .unwrap();
}
