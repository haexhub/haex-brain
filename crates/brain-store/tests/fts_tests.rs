//! Device-local full-text index and structured lookup (T049, research R10). The first test
//! checks that FTS5 exists in the bundled SQLCipher build.

mod common;

use brain_core::claim::{Atom, ClaimStatus, Measure, Value};
use brain_core::intake::Content;
use brain_store::db::Raw;
use brain_store::fts::{self, lookup_key};
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::{count, db, read_both, rows, DEVICE, OTHER_DEVICE, UNKNOWN_DEVICE};
use rusqlite::Connection;

fn hits(conn: &Connection, device: &str, query: &str) -> Vec<String> {
    fts::search(&mut Raw(conn), device, query, 20)
        .unwrap()
        .into_iter()
        .map(|hit| hit.claim_id.to_string())
        .collect()
}

// ---- FTS5 in the bundled build ----

#[test]
fn fts5_is_available_in_the_bundled_sqlcipher_build() {
    let conn = Connection::open_in_memory().unwrap();
    let option: i64 = conn
        .query_row(
            "SELECT sqlite_compileoption_used('ENABLE_FTS5')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(option, 1, "SQLITE_ENABLE_FTS5 is not compiled in");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE probe USING fts5(text, tokenize = 'unicode61 remove_diacritics 2');
         INSERT INTO probe (text) VALUES ('Das mathematische Pendel');
         INSERT INTO probe (text) VALUES ('Quantenmechanik');",
    )
    .unwrap();
    let found: String = conn
        .query_row(
            "SELECT text FROM probe WHERE probe MATCH 'pendel OR pend*' ORDER BY rank",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(found, "Das mathematische Pendel");
}

#[test]
fn the_shipped_index_table_is_created_by_the_migrations() {
    let conn = db();
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM sqlite_master WHERE name = 'claim_fts_no_sync'",
            &[]
        ),
        1
    );
}

// ---- the index is rebuilt from claims ----

#[test]
fn rebuild_indexes_the_live_claims_of_this_device_and_search_finds_them() {
    let (mut conn, version) = seeded();
    let pendulum = add_free_text_claim(
        &mut conn,
        version,
        100,
        "Das Pendel schwingt um die Ruhelage.",
    );
    add_free_text_claim(
        &mut conn,
        version,
        101,
        "Ein Federpendel braucht eine Feder.",
    );
    let mass = add_structured_claim(&mut conn, version, 102, 0.5);

    assert_eq!(fts::rebuild(&mut conn, DEVICE).unwrap(), 3);
    assert_eq!(rows(&conn, "claim_fts_no_sync"), 3);
    assert_eq!(hits(&conn, DEVICE, "ruhelage"), vec![pendulum.to_string()]);
    assert_eq!(
        hits(&conn, DEVICE, "RUHELAGE"),
        vec![pendulum.to_string()],
        "case does not matter"
    );
    assert!(hits(&conn, DEVICE, "unbekannt").is_empty());
    assert!(
        hits(&conn, DEVICE, "mass pendel").contains(&mass.to_string()),
        "structured claims are searchable by their subject and property"
    );
    assert!(
        hits(&conn, OTHER_DEVICE, "ruhelage").is_empty(),
        "the index is per device"
    );
}

#[test]
fn the_index_can_be_dropped_and_rebuilt_to_the_same_content() {
    let (mut conn, version) = seeded();
    add_free_text_claim(&mut conn, version, 100, "Das Pendel schwingt.");
    add_free_text_claim(&mut conn, version, 101, "Das Pendel ruht.");
    fts::rebuild(&mut conn, DEVICE).unwrap();
    let before = hits(&conn, DEVICE, "pendel");
    assert_eq!(before.len(), 2);

    conn.execute("DELETE FROM claim_fts_no_sync", []).unwrap();
    assert!(hits(&conn, DEVICE, "pendel").is_empty());
    fts::rebuild(&mut conn, DEVICE).unwrap();
    fts::rebuild(&mut conn, DEVICE).unwrap();
    assert_eq!(hits(&conn, DEVICE, "pendel"), before);
    assert_eq!(
        rows(&conn, "claim_fts_no_sync"),
        2,
        "a second rebuild does not duplicate rows"
    );
}

#[test]
fn rebuilding_one_device_leaves_the_rows_of_another_alone() {
    let (mut conn, version) = seeded();
    add_free_text_claim(&mut conn, version, 100, "Das Pendel schwingt.");
    fts::rebuild(&mut conn, DEVICE).unwrap();
    fts::rebuild(&mut conn, OTHER_DEVICE).unwrap();
    fts::rebuild(&mut conn, DEVICE).unwrap();
    assert_eq!(rows(&conn, "claim_fts_no_sync"), 2);
    assert_eq!(hits(&conn, OTHER_DEVICE, "pendel").len(), 1);
}

#[test]
fn a_retired_claim_leaves_the_index_when_it_is_reindexed() {
    let (mut conn, version) = seeded();
    let claim = add_free_text_claim(&mut conn, version, 100, "Das Pendel schwingt.");
    fts::rebuild(&mut conn, DEVICE).unwrap();
    wiki_repo::set_claim_status(&conn, claim, ClaimStatus::Retired).unwrap();
    fts::reindex_claim(&conn, DEVICE, claim).unwrap();
    assert!(hits(&conn, DEVICE, "pendel").is_empty());

    wiki_repo::set_claim_status(&conn, claim, ClaimStatus::Integrated).unwrap();
    fts::reindex_claim(&conn, DEVICE, claim).unwrap();
    fts::reindex_claim(&conn, DEVICE, claim).unwrap();
    assert_eq!(hits(&conn, DEVICE, "pendel").len(), 1);
    assert_eq!(rows(&conn, "claim_fts_no_sync"), 1);
}

#[test]
fn the_index_follows_the_current_revision() {
    let (mut conn, version) = seeded();
    let claim = add_free_text_claim(&mut conn, version, 100, "Das Pendel schwingt.");
    let first = wiki_repo::current_revision(&mut Raw(&conn), claim)
        .unwrap()
        .unwrap();
    let changed = Content::FreeText("Das Pendel ruht in der Mitte.".into());
    wiki_repo::append_revision(
        &conn,
        vocabulary().units(),
        &NewRevision {
            id: uuid(9_000),
            claim_id: claim,
            parent: Some(first.id),
            content: &changed,
            author: Author::User,
            reason: "corrected",
            at: at(2_000_000),
        },
    )
    .unwrap();
    fts::rebuild(&mut conn, DEVICE).unwrap();
    assert!(hits(&conn, DEVICE, "schwingt").is_empty());
    assert_eq!(hits(&conn, DEVICE, "mitte").len(), 1);
}

#[test]
fn an_unregistered_device_cannot_hold_an_index() {
    let (mut conn, version) = seeded();
    let claim = add_free_text_claim(&mut conn, version, 100, "Das Pendel schwingt.");
    let rebuild = fts::rebuild(&mut conn, UNKNOWN_DEVICE);
    assert!(
        matches!(rebuild, Err(StoreError::NotFound { what: "device", .. })),
        "{rebuild:?}"
    );
    assert!(fts::reindex_claim(&conn, UNKNOWN_DEVICE, claim).is_err());
    assert_eq!(rows(&conn, "claim_fts_no_sync"), 0);
}

// ---- deterministic order and safe queries ----

#[test]
fn equal_matches_come_back_in_a_fixed_order_by_claim_id() {
    let (test, mut conn, version) = seeded_crdt("equal-matches-come-back");
    for n in [105, 103, 104, 101, 102] {
        add_free_text_claim(&mut conn, version, n, "Das Pendel schwingt.");
    }
    fts::rebuild(&mut conn, DEVICE).unwrap();
    let first = hits(&conn, DEVICE, "pendel");
    assert_eq!(first.len(), 5);
    let mut sorted = first.clone();
    sorted.sort();
    assert_eq!(first, sorted, "ties are broken by claim id");
    for _ in 0..3 {
        assert_eq!(hits(&conn, DEVICE, "pendel"), first);
    }
    assert_eq!(
        read_both!(test, |db| fts::search(db, DEVICE, "pendel", 2))
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn query_text_is_data_not_fts_syntax() {
    let (test, mut conn, version) = seeded_crdt("query-text-is-data");
    add_free_text_claim(&mut conn, version, 100, "Das Pendel schwingt.");
    fts::rebuild(&mut conn, DEVICE).unwrap();
    for query in [
        "pendel AND",
        "\"pendel",
        "NEAR(pendel",
        "pendel*",
        "col:pendel",
        "-pendel",
        "",
        "   ",
        "\"\"",
    ] {
        let result = read_both!(test, |db| fts::search(db, DEVICE, query, 5));
        assert!(result.is_ok(), "{query:?}: {result:?}");
    }
    assert_eq!(
        hits(&conn, DEVICE, "pendel OR unbekannt").len(),
        0,
        "OR is a word, all words must match"
    );
}

// ---- structured lookup by subject and property ----

#[test]
fn a_structured_claim_is_found_by_its_subject_and_property() {
    let (test, mut conn, version) = seeded_crdt("a-structured-claim-is");
    let claim = add_structured_claim(&mut conn, version, 100, 0.5);
    let subject = Atom::Surface("pendel".into());

    let found = read_both!(test, |db| fts::lookup_structured(
        db,
        &subject,
        Some(&Atom::Term("mass".into()))
    ))
    .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].claim_id, claim);
    let revision = read_both!(test, |db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap();
    assert_eq!(found[0].revision_id, revision.id);

    assert_eq!(
        read_both!(test, |db| fts::lookup_structured(db, &subject, None))
            .unwrap()
            .len(),
        1
    );
    assert!(read_both!(test, |db| fts::lookup_structured(
        db,
        &subject,
        Some(&Atom::Term("length".into()))
    ))
    .unwrap()
    .is_empty());
    assert!(read_both!(test, |db| fts::lookup_structured(
        db,
        &Atom::Surface("Feder".into()),
        None
    ))
    .unwrap()
    .is_empty());
}

#[test]
fn the_lookup_key_ignores_case_and_spacing_of_a_phrase_but_not_the_kind_of_atom() {
    assert_eq!(
        lookup_key(&Atom::Surface("  Mathematisches   PENDEL ".into())),
        lookup_key(&Atom::Surface("mathematisches pendel".into()))
    );
    assert_ne!(
        lookup_key(&Atom::Surface("mass".into())),
        lookup_key(&Atom::Term("mass".into()))
    );
}

#[test]
fn the_lookup_sees_only_the_current_revision_of_a_live_claim() {
    let (test, mut conn, version) = seeded_crdt("the-lookup-sees-only");
    let claim = add_structured_claim(&mut conn, version, 100, 0.5);
    let first = read_both!(test, |db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap();
    let mut other = pendulum(0.5);
    other.subject = Atom::Surface("Federpendel".into());
    other.value = Value::Measure(Measure {
        value: 0.5,
        unit: "kg".into(),
        uncertainty: None,
    });
    let content = Content::Structured(other);
    wiki_repo::append_revision(
        &conn,
        vocabulary().units(),
        &NewRevision {
            id: uuid(9_000),
            claim_id: claim,
            parent: Some(first.id),
            content: &content,
            author: Author::Code {
                rule: "rename".into(),
            },
            reason: "subject renamed",
            at: at(2_000_000),
        },
    )
    .unwrap();

    assert!(read_both!(test, |db| fts::lookup_structured(
        db,
        &Atom::Surface("Pendel".into()),
        None
    ))
    .unwrap()
    .is_empty());
    assert_eq!(
        read_both!(test, |db| fts::lookup_structured(
            db,
            &Atom::Surface("Federpendel".into()),
            None
        ))
        .unwrap()
        .len(),
        1
    );

    wiki_repo::set_claim_status(&conn, claim, ClaimStatus::Retired).unwrap();
    assert!(read_both!(test, |db| fts::lookup_structured(
        db,
        &Atom::Surface("Federpendel".into()),
        None
    ))
    .unwrap()
    .is_empty());
}

#[test]
fn free_text_claims_have_no_structured_lookup() {
    let (test, mut conn, version) = seeded_crdt("free-text-claims-have");
    add_free_text_claim(&mut conn, version, 100, "Das Pendel schwingt.");
    assert!(read_both!(test, |db| fts::lookup_structured(
        db,
        &Atom::Surface("Pendel".into()),
        None
    ))
    .unwrap()
    .is_empty());
}

#[test]
fn the_lookup_picks_the_current_leaf_before_it_filters_by_subject() {
    let (test, mut conn, version) = seeded_crdt("the-lookup-picks-the");
    let claim = add_structured_claim(&mut conn, version, 100, 0.5);
    let first = read_both!(test, |db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap();
    // Two concurrent edits of the first revision: sibling leaves about different subjects.
    for (id, subject, seconds) in [
        (uuid(9_001), "Federpendel", 2_000_000),
        (uuid(9_002), "Kugelpendel", 3_000_000),
    ] {
        let mut value = pendulum(0.5);
        value.subject = Atom::Surface(subject.into());
        let content = Content::Structured(value);
        wiki_repo::append_revision(
            &conn,
            units(),
            &NewRevision {
                id,
                claim_id: claim,
                parent: Some(first.id),
                content: &content,
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "concurrent edit",
                at: at(seconds),
            },
        )
        .unwrap();
    }
    let current = read_both!(test, |db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap();
    assert_eq!(current.id, uuid(9_002), "the later leaf wins");

    let lookup = |subject: &str| {
        read_both!(test, |db| fts::lookup_structured(
            db,
            &Atom::Surface(subject.into()),
            None
        ))
        .unwrap()
    };
    assert!(
        lookup("Federpendel").is_empty(),
        "the older sibling leaf is not current"
    );
    assert!(lookup("Pendel").is_empty(), "nor is the superseded root");
    let hits = lookup("Kugelpendel");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].revision_id, uuid(9_002));
}

#[test]
fn the_lookup_filters_the_current_leaf_by_property() {
    let (test, mut conn, version) = seeded_crdt("the-lookup-filters-the");
    let claim = add_structured_claim(&mut conn, version, 100, 0.5);
    let first = read_both!(test, |db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap();
    let mut length = pendulum(0.5);
    length.property = Some(Atom::Term("length".into()));
    let content = Content::Structured(length);
    wiki_repo::append_revision(
        &conn,
        units(),
        &NewRevision {
            id: uuid(9_001),
            claim_id: claim,
            parent: Some(first.id),
            content: &content,
            author: Author::Code {
                rule: "edit".into(),
            },
            reason: "property corrected",
            at: at(2_000_000),
        },
    )
    .unwrap();

    let subject = Atom::Surface("Pendel".into());
    assert!(read_both!(test, |db| fts::lookup_structured(
        db,
        &subject,
        Some(&Atom::Term("mass".into()))
    ))
    .unwrap()
    .is_empty());
    assert_eq!(
        read_both!(test, |db| fts::lookup_structured(
            db,
            &subject,
            Some(&Atom::Term("length".into()))
        ))
        .unwrap()
        .len(),
        1
    );
}
