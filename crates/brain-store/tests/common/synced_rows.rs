//! One valid row, or as few as the rules need, for every synchronised table, in an order that
//! satisfies their foreign keys and insert triggers. `$A`, `$B` and `$C` stand for hashes and
//! `$DEVICE` for the registered device. The schema cannot check that a key derived from other
//! columns (T141l) was derived, so these rows give such keys short literal ids.

#![allow(dead_code)]

use rusqlite::Connection;

use super::DEVICE;

/// Table, columns and values of each row.
pub const ROWS: &[(&str, &str, &str)] = &[
    (
        "expert",
        "id, name, domain_description",
        "'e1', 'Physik', 'Mechanik'",
    ),
    ("wiki", "id, expert_id", "'w1', 'e1'"),
    (
        "page",
        "id, origin_id, wiki_id, title, kind",
        "'p1', 'o1', 'w1', 'Pendel', 'concept'",
    ),
    (
        "page",
        "id, origin_id, wiki_id, title, kind",
        "'f1', 'o2', 'w1', 'SI-Einheiten', 'frame'",
    ),
    ("page_link", "id, from_page, to_page", "'pl1', 'p1', 'f1'"),
    (
        "page_name",
        "id, title_id, page_id, title, named_at",
        "'pn1', 'pt1', 'p1', 'Fadenpendel', 't'",
    ),
    ("page_trash", "id, trashed, at", "'p1', 1, 't'"),
    (
        "page_version",
        "id, page_id, text, size, author_kind, author_ref, reason, at",
        "'pv1', 'p1', 'Ein Satz.', 9, 'user', 'me', 'edit', 't'",
    ),
    (
        "page_version_parent",
        "id, version_id, parent_version_id",
        "'pvp1', 'pv1', 'pv0'",
    ),
    (
        "page_version_link",
        "id, version_id, to_page_id, heading, alias, embed",
        "'pvl1', 'pv1', 'f1', '', '', 0",
    ),
    (
        "page_version_claim_ref",
        "id, version_id, claim_id, embed",
        "'pvc1', 'pv1', 'c1', 0",
    ),
    (
        "page_version_tag",
        "id, version_id, tag",
        "'pvt1', 'pv1', 'physik'",
    ),
    (
        "page_version_property",
        "id, version_id, key, value, position",
        "'pvq1', 'pv1', 'status', 'draft', 0",
    ),
    (
        "claim",
        "id, origin_id, page_id, class, type, kind, status, evidence_status, fact_release,
         frame_independent, recheck, derived",
        "'c1', 'o3', 'p1', 'structured', 'measured_value', 'fact', 'integrated',
         'single_source', 'none', 0, 0, 0",
    ),
    (
        "claim",
        "id, origin_id, page_id, class, type, kind, status, fact_release, frame_independent,
         recheck, derived",
        "'c2', 'o4', 'p1', 'free_text', 'opinion', 'position', 'integrated', 'none', 1, 0, 1",
    ),
    (
        "claim_revision",
        "id, claim_id, text, duplicate_key, author_kind, author_ref, reason, at",
        "'r1', 'c1', 'Pendel', 'k1', 'user', 'me', 'intake', 't'",
    ),
    (
        "structured_value",
        "id, claim_revision_id, subject, value, scope, qualifiers, polarity, qualification,
         bound_qualifiers, subject_key",
        "'sv1', 'r1', 's', 'v', 'sc', '[]', 'affirmed', 'q', '[]', 's'",
    ),
    (
        "rendering",
        "id, claim_revision_id, text, language, machine_made",
        "'rd1', 'r1', 'Pendel', 'de', 1",
    ),
    ("blob", "sha256, size", "'$A', 3"),
    (
        "source",
        "id, origin_id, locator, kind, type, license_status",
        "'s1', 'o5', 'file:a.txt', 'primary', 'text_file', 'unknown'",
    ),
    (
        "source",
        "id, origin_id, locator, kind, type, license_status",
        "'s2', 'o6', 'file:b.txt', 'secondary', 'text_file', 'unknown'",
    ),
    (
        "source_version",
        "id, source_id, archive_hash, byte_size, retrieved_at, retrieved_from,
         acquired_on_device",
        "'v1', 's1', '$A', 3, 't', 'file:a.txt', 'dev'",
    ),
    (
        "source_extraction",
        "id, source_version_id, text_hash, extractor_version, normalizer_version",
        "'x1', 'v1', '$B', 'plain/1', 'norm/1'",
    ),
    (
        "quote",
        "id, source_extraction_id, text, language, span_start, span_end, normalized_start,
         normalized_end, excerpt_text, excerpt_start, excerpt_end, excerpt_cut, verified_at,
         verified_on_device, verifier_version",
        "'q1', 'x1', 'abc', 'de', 0, 3, 0, 3, 'abc', 0, 3, 'quote_only', 't', 'dev', 'v'",
    ),
    (
        "quote_check",
        "id, quote_id, checked_at, checked_on_device, outcome, verifier_version",
        "'qc1', 'q1', 't', 'dev', 'unreachable', 'v'",
    ),
    ("claim_quote", "id, claim_id, quote_id", "'cq1', 'c1', 'q1'"),
    (
        "claim_frame",
        "id, claim_id, frame_id, basis",
        "'cf1', 'c1', 'f1', 'inferred'",
    ),
    (
        "claim_derivation",
        "id, claim_id, from_claim_id",
        "'cd1', 'c2', 'c1'",
    ),
    (
        "disagreement",
        "id, claim_a, claim_b, reason, certainty, detector, detected_at",
        "'dg1', 'c1', 'c2', 'unclear', 'possible', 'structured_rule', 't'",
    ),
    (
        "disagreement_settlement",
        "id, disagreement_id, status, at",
        "'ds1', 'dg1', 'dismissed_as_false_alarm', 't'",
    ),
    (
        "user_position",
        "id, text, holder, at",
        "'up1', 'Beides gilt.', 'user', 't'",
    ),
    (
        "user_position_claim",
        "id, user_position_id, claim_id",
        "'upc1', 'up1', 'c1'",
    ),
    (
        "model_identity",
        "id, name, version, adapter_name, adapter_version, weights_fingerprint, settings_hash",
        "'mi1', 'qwen', '3-8b', '', '', 'f', 's'",
    ),
    (
        "model_record",
        "id, actor_kind, purpose, model_identity_id, settings, input_fingerprint, output, at",
        "'mr1', 'user', 'read_structure', 'mi1', '{}', '$A', 'x', 't'",
    ),
    (
        "model_record_input",
        "id, model_record_id, kind, content_id",
        "'mri1', 'mr1', 'claim_revision', 'r1'",
    ),
    (
        "proposal",
        "id, actor_kind, claim_draft, source_ref, stage, check_results, proposed_at",
        "'pr1', 'user', '{}', '[]', 'proposed', '[]', 't'",
    ),
    (
        "removed_content",
        "id, kind, removed_at, reason",
        "'rm1', 'quote', 't', 'asked'",
    ),
    (
        "removed_content_blob",
        "id, removed_content_id, sha256",
        "'rb1', 'rm1', '$C'",
    ),
    (
        "proposal_payload_removal",
        "id, proposal_id, removed_content_id",
        "'pp1', 'pr1', 'rm1'",
    ),
    (
        "full_copy",
        "id, source_version_id, original_blob, requested_at, made_on_device",
        "'fc1', 'v1', '$A', 't', 'dev'",
    ),
    (
        "full_copy_extraction",
        "id, source_version_id, source_extraction_id, text_blob",
        "'fx1', 'v1', 'x1', '$A'",
    ),
    (
        "credibility_rating",
        "id, source_id, level, reasons, set_by, at",
        "'cr1', 's1', 'high', '[]', 'user', 't'",
    ),
    (
        "relies_on",
        "id, source_id, primary_source_id",
        "'ro1', 's2', 's1'",
    ),
    (
        "archive_location_report",
        "id, sha256, vault_device_uuid, present, checked_at",
        "'ar1', '$A', '$DEVICE', 1, 't'",
    ),
];

/// The values of a row with its placeholders filled in.
pub fn values(row: &str) -> String {
    row.replace("$A", &"a".repeat(64))
        .replace("$B", &"b".repeat(64))
        .replace("$C", &"c".repeat(64))
        .replace("$DEVICE", DEVICE)
}

/// Inserts every row of [`ROWS`], each also setting the `extra` columns to their values.
/// Returns the tables whose insert failed, with the error.
pub fn insert_all(conn: &Connection, extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut failures = Vec::new();
    for (table, columns, row) in ROWS {
        let (mut columns, mut row) = (columns.to_string(), values(row));
        for (column, value) in extra {
            columns.push_str(&format!(", {column}"));
            row.push_str(&format!(", '{value}'"));
        }
        let sql = format!("INSERT INTO {table} ({columns}) VALUES ({row})");
        if let Err(error) = conn.execute(&sql, []) {
            failures.push((table.to_string(), error.to_string()));
        }
    }
    failures
}
