//! Page versions in the store (T148, FR-101, FR-107, FR-108): a version is immutable and names its
//! parents, the rows derived from its text are written with it or not at all, and references that
//! may point at nothing are stored and resolve later.

mod common;

use brain_core::ids::PageId;
use brain_core::page_text::{parse, MAX_TEXT_BYTES};
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, Author, NewPage, NewPageVersion, PageKind};
use brain_store::StoreError;
use common::fixtures::*;
use common::page_versions::{heads, save, save_at, version_id, versions};
use common::TestDb;

const CLAIM: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e5f";

fn wiki() -> TestDb {
    let test = common::test_db();
    seed_wiki(&test);
    test
}

// ---- history: the first version, an edit, a merge ----

#[test]
fn the_first_version_has_no_parent_an_edit_one_and_a_merge_several() {
    let test = wiki();
    let page = page_id(PAGE);
    save(&test, page, 1, &[], "Erste Fassung.").unwrap();
    save(&test, page, 2, &[1], "Zweite Fassung.").unwrap();
    save(&test, page, 3, &[1], "Eine andere zweite.").unwrap();
    save(&test, page, 4, &[2, 3], "Zusammengeführt.").unwrap();

    let stored = versions(&test, page);
    assert_eq!(stored.len(), 4);
    assert_eq!(stored[0].parents, vec![]);
    assert_eq!(stored[1].parents, vec![version_id(1)]);
    assert_eq!(stored[3].parents, vec![version_id(2), version_id(3)]);
    assert_eq!(stored[3].text.as_deref(), Some("Zusammengeführt."));
    assert_eq!(stored[3].size, "Zusammengeführt.".len());
    assert_eq!(stored[3].author, Author::User);
}

#[test]
fn heads_are_the_versions_no_other_version_names_as_a_parent() {
    let test = wiki();
    let page = page_id(PAGE);
    assert!(heads(&test, page).is_empty());
    assert!(test
        .read(|db| wiki_repo::current_text(db, page))
        .unwrap()
        .is_none());

    save(&test, page, 1, &[], "Eins.").unwrap();
    assert_eq!(heads(&test, page), vec![version_id(1)]);

    save(&test, page, 2, &[1], "Zwei.").unwrap();
    save(&test, page, 3, &[1], "Drei.").unwrap();
    assert_eq!(
        heads(&test, page),
        vec![version_id(3), version_id(2)],
        "a fork has two heads, newest first"
    );

    save(&test, page, 4, &[2, 3], "Vier.").unwrap();
    assert_eq!(heads(&test, page), vec![version_id(4)]);
    let current = test
        .read(|db| wiki_repo::current_text(db, page))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, version_id(4));
}

#[test]
fn history_and_heads_order_decoded_timestamps_past_year_9999() {
    let test = wiki();
    let page = page_id(PAGE);
    save_at(
        &test,
        page,
        1,
        &[],
        "Start.",
        brain_core::ports::Timestamp::from_unix_seconds(253_370_764_800), // 9999-01-01
    )
    .unwrap();
    save_at(
        &test,
        page,
        2,
        &[1],
        "Later.",
        brain_core::ports::Timestamp::from_unix_seconds(253_402_300_800), // 10000-01-01
    )
    .unwrap();
    save_at(
        &test,
        page,
        3,
        &[1],
        "Earlier fork.",
        brain_core::ports::Timestamp::from_unix_seconds(253_402_300_799), // 9999-12-31
    )
    .unwrap();

    let history = versions(&test, page);
    assert_eq!(
        history.iter().map(|version| version.id).collect::<Vec<_>>(),
        vec![version_id(1), version_id(3), version_id(2)]
    );
    assert_eq!(heads(&test, page), vec![version_id(2), version_id(3)]);
    let current = test
        .read(|db| wiki_repo::current_text(db, page))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, version_id(2));
}

#[test]
fn the_heads_of_one_page_do_not_depend_on_another_page() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Eins.").unwrap();
    save(&test, page_id(FRAME), 2, &[], "Anderes.").unwrap();
    assert_eq!(heads(&test, page_id(PAGE)), vec![version_id(1)]);
    assert_eq!(heads(&test, page_id(FRAME)), vec![version_id(2)]);
}

// ---- refusals write nothing ----

#[test]
fn a_parent_of_another_page_is_refused_and_nothing_is_written() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Eins.").unwrap();
    save(&test, page_id(FRAME), 2, &[], "Anderes.").unwrap();

    let error = save(&test, page_id(PAGE), 3, &[2], "Zwei.").unwrap_err();

    assert!(
        matches!(
            error,
            StoreError::Invalid {
                field: "parents",
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(test.rows("page_version"), 2);
    assert_eq!(test.rows("page_version_parent"), 0);
}

#[test]
fn an_unknown_parent_is_refused() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Eins.").unwrap();
    let error = save(&test, page_id(PAGE), 2, &[99], "Zwei.").unwrap_err();
    assert!(matches!(error, StoreError::NotFound { .. }), "{error}");
    assert_eq!(test.rows("page_version"), 1);
}

#[test]
fn a_page_with_versions_needs_a_parent_and_a_repeated_parent_is_refused() {
    let test = wiki();
    let page = page_id(PAGE);
    save(&test, page, 1, &[], "Eins.").unwrap();

    let error = save(&test, page, 2, &[], "Neu angefangen.").unwrap_err();
    assert!(
        matches!(
            error,
            StoreError::Invalid {
                field: "parents",
                ..
            }
        ),
        "{error}"
    );
    let error = save(&test, page, 2, &[1, 1], "Doppelt.").unwrap_err();
    assert!(
        matches!(
            error,
            StoreError::Invalid {
                field: "parents",
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(test.rows("page_version"), 1);
}

#[test]
fn a_page_that_does_not_exist_is_refused() {
    let test = wiki();
    let error = save(&test, page_id(9_999), 1, &[], "Eins.").unwrap_err();
    assert!(matches!(error, StoreError::NotFound { .. }), "{error}");
    assert_eq!(test.rows("page_version"), 0);
}

#[test]
fn a_text_over_256_kib_is_refused_and_one_of_exactly_that_size_is_kept() {
    let test = wiki();
    let page = page_id(PAGE);
    let rules = &vocabulary().language("de").unwrap().sentences;
    let parsed = parse("", rules).unwrap();
    let write = |n: u128, text: &str| {
        test.write(|tx| {
            wiki_repo::append_page_version(
                tx,
                &NewPageVersion {
                    id: version_id(n),
                    page_id: page,
                    parents: &[],
                    text,
                    parsed: &parsed,
                    author: Author::User,
                    reason: "edit",
                    at: at(1),
                },
            )
        })
    };

    let too_long = "a".repeat(MAX_TEXT_BYTES + 1);
    let error = write(1, &too_long).unwrap_err();
    assert!(
        matches!(error, StoreError::Invalid { field: "text", .. }),
        "{error}"
    );
    assert_eq!(test.rows("page_version"), 0);

    write(2, &"a".repeat(MAX_TEXT_BYTES)).unwrap();
    assert_eq!(versions(&test, page)[0].size, MAX_TEXT_BYTES);
}

#[test]
fn a_write_to_a_removed_version_id_is_refused() {
    let test = wiki();
    let page = page_id(PAGE);
    save(&test, page, 1, &[], "Eins.").unwrap();
    test.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason)
         VALUES (?1, 'page_version', 't', 'x')",
        &[&uuid(7).to_string()],
    )
    .unwrap();

    let error = save(&test, page, 7, &[1], "Wieder da.").unwrap_err();

    assert!(matches!(error, StoreError::Removed { .. }), "{error}");
    assert_eq!(test.rows("page_version"), 1);
}

// ---- immutability ----

#[test]
fn a_version_cannot_be_changed_or_deleted() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Eins.").unwrap();
    let id = uuid(1).to_string();

    let update = test
        .execute(
            "UPDATE page_version SET text = 'anders' WHERE id = ?1",
            &[&id],
        )
        .unwrap_err();
    assert!(update.to_string().contains("page_version"), "{update}");
    let delete = test
        .execute("DELETE FROM page_version WHERE id = ?1", &[&id])
        .unwrap_err();
    assert!(delete.to_string().contains("page_version"), "{delete}");
    assert_eq!(
        versions(&test, page_id(PAGE))[0].text.as_deref(),
        Some("Eins.")
    );
}

#[test]
fn a_removed_version_is_scrubbed_keeps_its_ancestry_and_drops_out_of_the_reads() {
    let test = wiki();
    let page = page_id(PAGE);
    save(&test, page, 1, &[], "Eins mit #tag und [[Ziel]].").unwrap();
    save(&test, page, 2, &[1], "Zwei.").unwrap();
    assert_eq!(test.rows("page_version_tag"), 1);
    let id = uuid(1).to_string();
    test.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason)
         VALUES (?1, 'page_version', 't', 'x')",
        &[&id],
    )
    .unwrap();

    test.execute(
        "UPDATE page_version SET text = NULL, author_kind = 'code', author_ref = 'removed',
                reason = 'removed' WHERE id = ?1",
        &[&id],
    )
    .unwrap();
    test.execute("DELETE FROM page_version_tag WHERE version_id = ?1", &[&id])
        .unwrap();
    test.execute(
        "DELETE FROM page_version_link WHERE version_id = ?1",
        &[&id],
    )
    .unwrap();

    assert_eq!(test.rows("page_version"), 2, "the version stays");
    assert_eq!(test.rows("page_version_parent"), 1, "the ancestry stays");
    let stored = versions(&test, page);
    assert_eq!(stored.len(), 1, "a removed version is not read");
    assert_eq!(stored[0].parents, vec![version_id(1)]);
    assert_eq!(heads(&test, page), vec![version_id(2)]);
}

// ---- derived rows ----

#[test]
fn the_derived_rows_are_written_with_the_version() {
    let test = wiki();
    let text = format!(
        "---\nstatus: entwurf\naliases: [Pendel, Schwinger]\n---\n\
         Siehe [[Pendel#Periode|die Periode]] und ![[SI-Einheiten]] #physik/mechanik. \
         Belegt durch {{{{claim:{CLAIM}}}}}.\n"
    );
    save(&test, page_id(PAGE), 1, &[], &text).unwrap();

    assert_eq!(test.rows("page_version_link"), 2);
    assert_eq!(test.rows("page_version_claim_ref"), 1);
    assert_eq!(test.rows("page_version_tag"), 1);
    assert_eq!(test.rows("page_version_property"), 3);
    let link: (String, String, bool) = test.row(
        "SELECT heading, alias, embed FROM page_version_link WHERE embed = 0",
        &[],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    );
    assert_eq!(link, ("Periode".into(), "die Periode".into(), false));
}

#[test]
fn property_values_are_stored_as_plain_text_and_the_key_type_is_an_ordinary_key() {
    let test = wiki();
    save(
        &test,
        page_id(PAGE),
        1,
        &[],
        "---\ntype: Buch\nrating: 007\nread: 2026-11-03\ndone: true\nstatus: [a, b]\n---\nText.\n",
    )
    .unwrap();

    let not_text: i64 = test.row(
        "SELECT count(*) FROM page_version_property WHERE typeof(value) != 'text'",
        &[],
        |row| row.get(0),
    );
    assert_eq!(not_text, 0);
    for (key, value) in [("rating", "007"), ("read", "2026-11-03"), ("done", "true")] {
        let stored: String = test.row(
            "SELECT value FROM page_version_property WHERE key = ?1",
            &[&key],
            |row| row.get(0),
        );
        assert_eq!(stored, value, "{key}");
    }
    let typed: i64 = test.row(
        "SELECT count(*) FROM page_version_property WHERE key = 'type' AND value = 'Buch'",
        &[],
        |row| row.get(0),
    );
    assert_eq!(typed, 1);
    assert_eq!(test.rows("page_version_property"), 6);
}

#[test]
fn a_link_without_heading_or_alias_is_stored_with_empty_text_and_not_twice() {
    let test = wiki();
    save(
        &test,
        page_id(PAGE),
        1,
        &[],
        "[[Ziel]] und [[Ziel|]] und [[Ziel#]].",
    )
    .unwrap();
    let rows: Vec<(String, String)> =
        test.all("SELECT heading, alias FROM page_version_link", &[], |row| {
            Ok((row.get(0)?, row.get(1)?))
        });
    assert_eq!(rows, vec![(String::new(), String::new())]);
}

#[test]
fn a_link_to_a_page_that_does_not_exist_resolves_once_the_page_is_added() {
    let test = wiki();
    save(&test, page_id(PAGE), 1, &[], "Mehr bei [[Resonanz]].").unwrap();
    let resolved = |test: &TestDb| -> i64 {
        test.count(
            "SELECT count(*) FROM page_version_link l JOIN page p ON p.id = l.to_page_id",
            &[],
        )
    };
    let target = PageId::derive(uuid(2), "Resonanz");
    let stored: String = test.one("SELECT to_page_id FROM page_version_link", &[]);
    assert_eq!(stored, target.to_string());
    assert_eq!(resolved(&test), 0, "no such page yet");

    test.write(|tx| {
        wiki_repo::add_page(
            tx,
            &NewPage {
                id: target,
                wiki_id: uuid(2),
                title: "Resonanz",
                kind: PageKind::Concept,
            },
        )
    })
    .unwrap();

    assert_eq!(resolved(&test), 1, "the same row now reaches the page");
}

#[test]
fn a_reference_to_an_unknown_claim_is_stored() {
    let test = wiki();
    save(
        &test,
        page_id(PAGE),
        1,
        &[],
        &format!("Behauptet {{{{claim:{CLAIM}}}}}."),
    )
    .unwrap();
    let stored: String = test.one("SELECT claim_id FROM page_version_claim_ref", &[]);
    assert_eq!(stored, CLAIM);
    assert_eq!(test.rows("claim"), 0);
}

/// Makes every insert of a tag fail, a failure the write before it cannot foresee.
fn fail_tags(test: &TestDb) {
    test.db
        .with_connection(|conn| {
            Ok(conn.execute_batch(
                "CREATE TEMP TRIGGER fail_tag BEFORE INSERT ON page_version_tag
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END",
            )?)
        })
        .unwrap();
}

#[test]
fn a_failing_derived_row_leaves_no_version_and_no_other_row() {
    let test = wiki();
    let page = page_id(PAGE);
    save(&test, page, 1, &[], "Eins.").unwrap();
    fail_tags(&test);

    assert!(save(&test, page, 2, &[1], "Zwei #tag und [[Ziel]].").is_err());

    assert_eq!(test.rows("page_version"), 1);
    assert_eq!(test.rows("page_version_parent"), 0);
    assert_eq!(test.rows("page_version_link"), 0);
    assert_eq!(heads(&test, page), vec![version_id(1)]);
}
