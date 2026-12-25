//! The wiki tables as SQL: one wiki per expert, many-to-many claim and quote, append-only
//! revisions and the columns that may change in place (T030, T046, FR-058). Quote evidence and
//! quote checks: `quote_schema_tests`.

mod common;

use common::{count, failure, plain_db, rows};
use rusqlite::Connection;

const HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO expert (id, name, domain_description) VALUES ('e1', 'Physik', 'Mechanik');
         INSERT INTO wiki (id, expert_id) VALUES ('w1', 'e1');
         INSERT INTO page (id, origin_id, wiki_id, title, kind) VALUES ('p1', 'p1', 'w1', 'Pendel', 'concept');
         INSERT INTO page (id, origin_id, wiki_id, title, kind) VALUES ('pf', 'pf', 'w1', 'Rahmen', 'frame');
         INSERT INTO claim (id, origin_id, page_id, class, type, kind, status, evidence_status,
                            fact_release, frame_independent, recheck, derived)
         VALUES ('c1', 'c1', 'p1', 'structured', 'measured_value', 'fact', 'integrated',
                 'single_source', 'none', 1, 0, 0);
         INSERT INTO claim_revision (id, claim_id, parent_revision_id, text, duplicate_key,
                                     author_kind, author_ref, reason, at)
         VALUES ('r1', 'c1', NULL, 'Masse 0,5 kg', 'k1', 'user', 'user', 'intake', '2026-01-01T00:00:00Z');
         INSERT INTO source (id, origin_id, locator, kind, type, license_status)
         VALUES ('s1', 's1', 'file:notes.txt', 'primary', 'text_file', 'unknown');
         INSERT INTO source_version (id, source_id, archive_hash, byte_size, retrieved_at,
                                     retrieved_from, acquired_on_device)
         VALUES ('sv1', 's1', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 12,
                 '2026-01-01T00:00:00Z', 'file:notes.txt', 'dev');
         INSERT INTO source_extraction (id, source_version_id, text_hash, extractor_version,
                                        normalizer_version)
         VALUES ('x1', 'sv1', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
                 'plain-text/1', 'quote-normalize/1');",
    )
    .unwrap();
}

fn seeded() -> Connection {
    let conn = plain_db();
    seed(&conn);
    conn
}

fn add_quote(conn: &Connection, id: &str) {
    conn.execute(
        "INSERT INTO quote (id, source_extraction_id, text, language, span_start, span_end,
                            normalized_start, normalized_end, excerpt_text, excerpt_start,
                            excerpt_end, excerpt_cut, verified_at, verified_on_device,
                            verifier_version)
         VALUES (?1, 'x1', 'Masse 0,5 kg', 'de', 0, 12, 0, 12, 'Masse 0,5 kg', 0, 12, 'paragraph',
                 '2026-01-01T00:00:00Z', 'dev', 'quote-verify/1')",
        [id],
    )
    .unwrap();
}

// ---- exactly one wiki per expert ----

#[test]
fn an_expert_has_at_most_one_wiki() {
    let conn = seeded();
    let error = failure(
        &conn,
        "INSERT INTO wiki (id, expert_id) VALUES ('w2', 'e1')",
        &[],
    );
    assert!(error.contains("UNIQUE"), "{error}");
}

#[test]
fn a_wiki_needs_its_expert() {
    let conn = plain_db();
    assert!(conn
        .execute(
            "INSERT INTO wiki (id, expert_id) VALUES ('w1', 'missing')",
            []
        )
        .is_err());
}

// ---- claim and quote are many-to-many ----

#[test]
fn a_claim_cites_several_quotes_and_a_quote_supports_several_claims() {
    let conn = seeded();
    conn.execute_batch(
        "INSERT INTO claim (id, origin_id, page_id, class, type, kind, status, evidence_status,
                            fact_release, frame_independent, recheck, derived)
         VALUES ('c2', 'c2', 'p1', 'structured', 'measured_value', 'fact', 'integrated',
                 'single_source', 'none', 1, 0, 0);",
    )
    .unwrap();
    add_quote(&conn, "q1");
    add_quote(&conn, "q2");
    for (claim, quote) in [("c1", "q1"), ("c1", "q2"), ("c2", "q1")] {
        conn.execute(
            "INSERT INTO claim_quote (id, claim_id, quote_id) VALUES (?1 || ?2, ?1, ?2)",
            [claim, quote],
        )
        .unwrap();
    }
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM claim_quote WHERE claim_id = 'c1'",
            &[]
        ),
        2
    );
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM claim_quote WHERE quote_id = 'q1'",
            &[]
        ),
        2
    );
    assert!(conn
        .execute(
            "INSERT INTO claim_quote (id, claim_id, quote_id) VALUES ('other', 'c1', 'q1')",
            []
        )
        .is_err());
}

// ---- append-only history ----

#[test]
fn a_revision_cannot_be_changed_or_deleted() {
    let conn = seeded();
    for column in [
        "text",
        "reason",
        "author_ref",
        "duplicate_key",
        "at",
        "claim_id",
        "position",
    ] {
        let error = failure(
            &conn,
            &format!("UPDATE claim_revision SET {column} = 'x' WHERE id = 'r1'"),
            &[],
        );
        assert!(error.contains("append-only"), "{column}: {error}");
    }
    let error = failure(&conn, "DELETE FROM claim_revision WHERE id = 'r1'", &[]);
    assert!(error.contains("append-only"), "{error}");
}

#[test]
fn rewriting_a_revision_with_its_own_values_is_not_a_change() {
    let conn = seeded();
    conn.execute("UPDATE claim_revision SET text = text WHERE id = 'r1'", [])
        .unwrap();
}

#[test]
fn a_new_revision_points_at_its_parent_instead_of_replacing_it() {
    let conn = seeded();
    conn.execute(
        "INSERT INTO claim_revision (id, claim_id, parent_revision_id, text, duplicate_key,
                                    author_kind, author_ref, reason, at)
         VALUES ('r2', 'c1', 'r1', 'Masse 0,6 kg', 'k2', 'code', 'rule-1', 'correction', '2026-01-02T00:00:00Z')",
        [],
    )
    .unwrap();
    assert_eq!(rows(&conn, "claim_revision"), 2);
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM claim_revision WHERE parent_revision_id = 'r1'",
            &[]
        ),
        1
    );
}

#[test]
fn a_revision_records_who_changed_it_and_why() {
    let conn = seeded();
    let bad = "INSERT INTO claim_revision (id, claim_id, text, duplicate_key, author_kind, author_ref, reason, at)
               VALUES ('r2', 'c1', 't', 'k', ?1, ?2, ?3, '2026-01-02T00:00:00Z')";
    for (kind, author, reason) in [
        ("robot", "x", "why"),
        ("user", "u", ""),
        ("user", "", "why"),
    ] {
        assert!(
            conn.execute(bad, [kind, author, reason]).is_err(),
            "{kind} {author} {reason:?}"
        );
    }
}

#[test]
fn structured_values_renderings_and_links_are_immutable_too() {
    let conn = seeded();
    conn.execute_batch(
        "INSERT INTO structured_value (id, claim_revision_id, subject, property, value, scope,
                                      qualifiers, polarity, qualification, bound_qualifiers,
                                      position, subject_key, property_key)
         VALUES ('sv1', 'r1', '{}', NULL, '{}', '[]', '[]', 'affirmed', '[]', '[]', NULL, 's', NULL);
         INSERT INTO rendering (id, claim_revision_id, text, language, machine_made, model_record_id)
         VALUES ('n1', 'r1', 'Die Masse betraegt 0,5 kg.', 'de', 1, NULL);
         INSERT INTO claim_frame (id, claim_id, frame_id, basis)
         VALUES ('cf1', 'c1', 'pf', 'stated_by_source');
         INSERT INTO claim (id, origin_id, page_id, class, type, kind, status, evidence_status,
                            fact_release, frame_independent, recheck, derived)
         VALUES ('c2', 'c2', 'p1', 'structured', 'measured_value', 'fact', 'integrated',
                 'single_source', 'none', 1, 0, 1);
         INSERT INTO claim_derivation (id, claim_id, from_claim_id) VALUES ('cd1', 'c2', 'c1');
         INSERT INTO page_link (id, from_page, to_page) VALUES ('pl1', 'p1', 'pf');",
    )
    .unwrap();
    for sql in [
        "UPDATE structured_value SET subject = 'x'",
        "UPDATE structured_value SET id = 'x'",
        "DELETE FROM structured_value",
        "UPDATE rendering SET text = 'x'",
        "DELETE FROM rendering",
        "UPDATE claim_frame SET basis = 'inferred'",
        "DELETE FROM claim_frame",
        "DELETE FROM claim_derivation",
        "UPDATE page_link SET to_page = 'p1'",
        "UPDATE page_link SET id = 'x'",
        "DELETE FROM page_link",
    ] {
        assert!(conn.execute(sql, []).is_err(), "{sql}");
    }
}

#[test]
fn a_rendering_is_always_marked_machine_made() {
    let conn = seeded();
    assert!(conn
        .execute(
            "INSERT INTO rendering (id, claim_revision_id, text, language, machine_made)
             VALUES ('n1', 'r1', 't', 'de', 0)",
            [],
        )
        .is_err());
}

#[test]
fn a_quote_is_immutable() {
    let conn = seeded();
    add_quote(&conn, "q1");
    for column in [
        "text",
        "source_extraction_id",
        "span_start",
        "excerpt_text",
        "excerpt_start",
        "excerpt_end",
        "excerpt_cut",
        "page",
        "verified_at",
        "verified_on_device",
    ] {
        let value = match column {
            "span_start" | "excerpt_start" => "1",
            "excerpt_end" | "page" => "13",
            "excerpt_cut" => "'words'",
            _ => "'x'",
        };
        let error = failure(
            &conn,
            &format!("UPDATE quote SET {column} = {value} WHERE id = 'q1'"),
            &[],
        );
        assert!(error.contains("append-only"), "{column}: {error}");
    }
    assert!(conn
        .execute("DELETE FROM quote WHERE id = 'q1'", [])
        .is_err());
}

// ---- only status columns change in place ----

#[test]
fn only_the_status_columns_of_a_claim_change_in_place() {
    let conn = seeded();
    conn.execute(
        "INSERT INTO page (id, origin_id, wiki_id, title, kind) VALUES ('p2', 'p2', 'w1', 'Andere', 'concept')",
        [],
    )
    .unwrap();
    conn.execute(
        "UPDATE claim SET status = 'disagreeing', evidence_status = 'contested', recheck = 1 WHERE id = 'c1'",
        [],
    )
    .unwrap();
    conn.execute("UPDATE claim SET status = 'retired' WHERE id = 'c1'", [])
        .unwrap();

    for (column, value) in [
        ("type", "'opinion'"),
        ("class", "'free_text'"),
        ("page_id", "'p2'"),
        ("origin_id", "'other'"),
        ("frame_independent", "0"),
        ("derived", "1"),
        ("recorded_at", "'2026-02-02T00:00:00Z'"),
        ("valid_from", "'2026-02-02T00:00:00Z'"),
    ] {
        let error = failure(
            &conn,
            &format!("UPDATE claim SET {column} = {value} WHERE id = 'c1'"),
            &[],
        );
        assert!(error.contains("only status columns"), "{column}: {error}");
    }
    assert!(conn
        .execute("DELETE FROM claim WHERE id = 'c1'", [])
        .is_err());
}

#[test]
fn claim_enumerations_are_checked() {
    let conn = seeded();
    for (column, value) in [
        ("status", "retracted"),
        ("evidence_status", "established"),
        ("fact_release", "assistant_released"),
        ("kind", "consensus"),
    ] {
        assert!(
            conn.execute(
                &format!("UPDATE claim SET {column} = '{value}' WHERE id = 'c1'"),
                []
            )
            .is_err(),
            "{column}"
        );
    }
}

#[test]
fn a_proposal_moves_forward_only_and_a_rejection_keeps_its_reason() {
    let conn = seeded();
    let insert = "INSERT INTO proposal (id, actor_kind, actor_ref, actor_level, claim_draft, source_ref,
                                        stage, check_results, rejection_reason, claim_id, proposed_at)
                  VALUES (?1, ?2, ?3, ?4, '{}', '[]', ?5, '{}', ?6, NULL, '2026-01-01T00:00:00Z')";
    conn.execute(insert, ["a", "user", "", "", "checked", ""])
        .unwrap_err();
    conn.execute(
        insert,
        rusqlite::params![
            "a",
            "user",
            None::<String>,
            None::<String>,
            "checked",
            None::<String>
        ],
    )
    .unwrap();
    conn.execute(
        "UPDATE proposal SET stage = 'integrated', claim_id = 'c1' WHERE id = 'a'",
        [],
    )
    .unwrap();
    let error = failure(
        &conn,
        "UPDATE proposal SET stage = 'checked' WHERE id = 'a'",
        &[],
    );
    assert!(error.contains("forward"), "{error}");

    let rejected_without_reason = conn.execute(
        insert,
        rusqlite::params![
            "b",
            "user",
            None::<String>,
            None::<String>,
            "rejected",
            None::<String>
        ],
    );
    assert!(rejected_without_reason.is_err());
    conn.execute(
        insert,
        rusqlite::params![
            "b",
            "user",
            None::<String>,
            None::<String>,
            "rejected",
            "quote not found"
        ],
    )
    .unwrap();

    for column in ["claim_draft", "actor_kind", "source_ref", "proposed_at"] {
        assert!(
            conn.execute(
                &format!("UPDATE proposal SET {column} = 'x' WHERE id = 'b'"),
                []
            )
            .is_err(),
            "{column}"
        );
    }
    assert!(conn
        .execute("DELETE FROM proposal WHERE id = 'b'", [])
        .is_err());
}

#[test]
fn removal_records_are_append_only() {
    let conn = seeded();
    conn.execute_batch(
        "INSERT INTO removed_content (id, kind, removed_at, reason) VALUES ('x', 'quote', '2026-01-01T00:00:00Z', 'license');",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO removed_content_blob (id, removed_content_id, sha256) VALUES ('b1', 'x', ?1)",
        [HASH],
    )
    .unwrap();
    for sql in [
        "UPDATE removed_content SET reason = 'other'",
        "DELETE FROM removed_content",
        "DELETE FROM removed_content_blob",
    ] {
        assert!(conn.execute(sql, []).is_err(), "{sql}");
    }
}

#[test]
fn page_titles_are_unique_within_a_wiki_so_that_links_resolve() {
    let conn = seeded();
    assert!(conn
        .execute(
            "INSERT INTO page (id, origin_id, wiki_id, title, kind) VALUES ('p2', 'p2', 'w1', 'Pendel', 'concept')",
            [],
        )
        .is_err());
    conn.execute(
        "INSERT INTO page (id, origin_id, wiki_id, title, kind) VALUES ('p2', 'p2', 'w1', 'Schwingung', 'overview')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO page_link (id, from_page, to_page) VALUES ('pl1', 'p1', 'p2')",
        [],
    )
    .unwrap();
    assert!(conn
        .execute(
            "INSERT INTO page (id, origin_id, wiki_id, title, kind) VALUES ('p3', 'p3', 'w1', 'X', 'chapter')",
            [],
        )
        .is_err());
}

#[test]
fn the_full_text_table_is_device_local_and_answers_queries() {
    let conn = plain_db();
    conn.execute(
        "INSERT INTO claim_fts_no_sync (claim_id, vault_device_uuid, text) VALUES ('c1', 'd', 'Das mathematische Pendel')",
        [],
    )
    .unwrap();
    let hit: String = conn
        .query_row(
            "SELECT claim_id FROM claim_fts_no_sync WHERE claim_fts_no_sync MATCH 'pendel'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(hit, "c1");
}
