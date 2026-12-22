//! Quote evidence and quote checks as SQL (T063c, FR-053, FR-094, FR-097): a quote names an
//! existing extraction and, for a repository, its file and lines; its excerpt holds the quote's
//! span and never changes; a quote check is append-only, shaped by its outcome, and leaves only
//! with its permanently removed quote.

mod common;

use common::{failure, plain_db, rows};
use rusqlite::{params, Connection};

const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// A document extraction `x1` and a repository file extraction `xr` of `src/lib.rs`.
fn seeded() -> Connection {
    let conn = plain_db();
    conn.execute_batch(&format!(
        "INSERT INTO source (id, origin_id, locator, kind, type, license_status)
         VALUES ('s1', 's1', 'file:a.txt', 'primary', 'text_file', 'unknown'),
                ('r1', 'r1', 'https://example.org/r.git', 'primary', 'repository', 'unknown');
         INSERT INTO source_version (id, source_id, archive_hash, byte_size, revision, retrieved_at,
                                     retrieved_from, acquired_on_device)
         VALUES ('v1', 's1', '{HASH}', 12, NULL, 't', 'x', 'dev'),
                ('vr', 'r1', '{HASH}', NULL, '0f1e', 't', 'x', 'dev');
         INSERT INTO source_extraction (id, source_version_id, path, text_hash, extractor_version,
                                        normalizer_version)
         VALUES ('x1', 'v1', NULL, '{HASH}', 'plain/1', 'n/1'),
                ('xr', 'vr', 'src/lib.rs', '{HASH}', 'plain/1', 'n/1');"
    ))
    .unwrap();
    conn
}

struct Quote<'a> {
    extraction: &'a str,
    excerpt: (i64, i64),
    cut: &'a str,
    path: Option<&'a str>,
    lines: (Option<i64>, Option<i64>),
}

const DOCUMENT: Quote<'static> = Quote {
    extraction: "x1",
    excerpt: (0, 20),
    cut: "paragraph",
    path: None,
    lines: (None, None),
};

fn insert(conn: &Connection, id: &str, quote: &Quote<'_>) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO quote (id, source_extraction_id, text, language, span_start, span_end,
                            normalized_start, normalized_end, excerpt_text, excerpt_start,
                            excerpt_end, excerpt_cut, path, line_start, line_end, verified_at,
                            verified_on_device, verifier_version)
         VALUES (?1, ?2, 'Masse', 'de', 5, 10, 5, 10, 'Die Masse ist klein.', ?3, ?4, ?5, ?6, ?7,
                 ?8, 't', 'dev', 'quote-verify/1')",
        params![
            id,
            quote.extraction,
            quote.excerpt.0,
            quote.excerpt.1,
            quote.cut,
            quote.path,
            quote.lines.0,
            quote.lines.1
        ],
    )
}

#[test]
fn a_quote_names_an_existing_extraction_and_its_excerpt_holds_the_quote() {
    let conn = seeded();
    insert(&conn, "q1", &DOCUMENT).unwrap();
    let error = insert(
        &conn,
        "q2",
        &Quote {
            extraction: "missing",
            ..DOCUMENT
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("unknown source extraction"), "{error}");
    for excerpt in [(6, 20), (0, 9)] {
        assert!(
            insert(
                &conn,
                "q3",
                &Quote {
                    excerpt,
                    ..DOCUMENT
                }
            )
            .is_err(),
            "{excerpt:?}"
        );
    }
    assert!(insert(
        &conn,
        "q4",
        &Quote {
            cut: "chapter",
            ..DOCUMENT
        }
    )
    .is_err());
    assert!(insert(
        &conn,
        "q5",
        &Quote {
            cut: "lines",
            ..DOCUMENT
        }
    )
    .is_err());
    assert_eq!(rows(&conn, "quote"), 1);
}

#[test]
fn a_repository_quote_cites_lines_of_its_extraction_file() {
    let conn = seeded();
    let repository = Quote {
        extraction: "xr",
        cut: "lines",
        path: Some("src/lib.rs"),
        lines: (Some(3), Some(4)),
        ..DOCUMENT
    };
    insert(&conn, "q1", &repository).unwrap();
    for (id, wrong) in [
        (
            "q2",
            Quote {
                path: Some("src/main.rs"),
                ..repository
            },
        ),
        (
            "q3",
            Quote {
                path: None,
                lines: (None, None),
                cut: "paragraph",
                ..repository
            },
        ),
        (
            "q4",
            Quote {
                lines: (Some(3), None),
                ..repository
            },
        ),
        (
            "q5",
            Quote {
                lines: (Some(4), Some(3)),
                ..repository
            },
        ),
        (
            "q6",
            Quote {
                lines: (Some(0), Some(1)),
                ..repository
            },
        ),
        (
            "q7",
            Quote {
                path: Some("src/lib.rs"),
                lines: (Some(1), Some(1)),
                ..DOCUMENT
            },
        ),
    ] {
        assert!(insert(&conn, id, &wrong).is_err(), "{id}");
    }
}

const ADD_CHECK: &str = "INSERT INTO quote_check (id, quote_id, checked_at, checked_on_device,
        outcome, observed_source_version_id, observed_source_extraction_id, verifier_version)
     VALUES (?1, 'q1', 't', 'dev', ?2, ?3, ?4, 'quote-verify/1')";

#[test]
fn a_quote_check_names_what_its_outcome_observed() {
    let conn = seeded();
    insert(&conn, "q1", &DOCUMENT).unwrap();
    let add = |id: &str, outcome: &str, version: Option<&str>, extraction: Option<&str>| {
        conn.execute(ADD_CHECK, params![id, outcome, version, extraction])
    };
    add("c1", "verified", Some("v1"), Some("x1")).unwrap();
    add("c2", "verified_against_full_copy", Some("v1"), Some("x1")).unwrap();
    add("c3", "quote_missing", Some("v1"), Some("x1")).unwrap();
    add("c4", "source_changed", Some("v2"), Some("x2")).unwrap();
    add("c5", "unreachable", None, None).unwrap();
    for (id, outcome, version, extraction) in [
        ("w1", "verified", Some("v1"), None),
        ("w2", "quote_missing", None, Some("x1")),
        ("w3", "source_changed", None, None),
        ("w4", "unreachable", Some("v1"), None),
        ("w5", "refuted", Some("v1"), Some("x1")),
    ] {
        assert!(add(id, outcome, version, extraction).is_err(), "{id}");
    }
}

#[test]
fn a_quote_check_never_changes_and_leaves_only_with_its_removed_quote() {
    let conn = seeded();
    insert(&conn, "q1", &DOCUMENT).unwrap();
    conn.execute(
        ADD_CHECK,
        params!["c1", "unreachable", None::<String>, None::<String>],
    )
    .unwrap();
    for column in ["checked_at", "checked_on_device", "verifier_version"] {
        let error = failure(
            &conn,
            &format!("UPDATE quote_check SET {column} = 'x'"),
            &[],
        );
        assert!(error.contains("append-only"), "{column}: {error}");
    }
    let delete = "DELETE FROM quote_check WHERE id = 'c1'";
    assert!(failure(&conn, delete, &[]).contains("quote_check"));
    conn.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason) VALUES ('q1', 'quote', 't', 'x')",
        [],
    )
    .unwrap();
    conn.execute(delete, []).unwrap();
}
