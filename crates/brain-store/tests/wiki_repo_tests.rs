//! The wiki repository: experts and pages, append-only revisions, renderings, the status
//! columns of a claim, and quote evidence and checks (T030, T048, T063g, FR-001, FR-094, R4).

mod common;

use brain_core::claim::{Atom, ClaimKind, ClaimStatus, EvidenceStatus};
use brain_core::ids::SourceVersionId;
use brain_core::intake::Content;
use brain_core::quote::ExcerptCut;
use brain_core::recheck::{CheckOutcome, CheckResult, RecordedCheck};
use brain_store::db::Transactions;
use brain_store::source_repo;
use brain_store::wiki_repo::{
    self, Author, NewExpert, NewPage, NewQuoteCheck, NewRendering, NewRevision, PageKind,
};
use brain_store::StoreError;
use common::fixtures::*;
use common::{read_both, test_db, TestDb, DEVICE};

// ---- experts, wikis, pages ----

#[test]
fn an_expert_gets_exactly_one_wiki_and_adding_another_changes_nothing_else() {
    let test = test_db();
    let new = |n: u128, name: &'static str| NewExpert {
        expert_id: uuid(n),
        wiki_id: uuid(n + 1),
        name,
        domain_description: "Gebiet",
    };
    test.write(|tx| wiki_repo::create_expert_with_wiki(tx, &new(1, "Physik")))
        .unwrap();
    test.write(|tx| wiki_repo::create_expert_with_wiki(tx, &new(10, "Mathematik")))
        .unwrap();
    assert_eq!(test.rows("expert"), 2);
    assert_eq!(test.rows("wiki"), 2);
    assert_eq!(
        test.read(|db| wiki_repo::wiki_of_expert(db, uuid(1)))
            .unwrap(),
        uuid(2)
    );
    assert_eq!(
        test.read(|db| wiki_repo::wiki_of_expert(db, uuid(10)))
            .unwrap(),
        uuid(11)
    );

    let again = NewExpert {
        expert_id: uuid(1),
        wiki_id: uuid(99),
        name: "Physik",
        domain_description: "Gebiet",
    };
    assert!(test
        .write(|tx| wiki_repo::create_expert_with_wiki(tx, &again))
        .is_err());
    assert_eq!((test.rows("expert"), test.rows("wiki")), (2, 2));
}

#[test]
fn an_expert_without_a_wiki_is_not_left_behind_when_the_wiki_fails() {
    let test = test_db();
    let expert = |n: u128, wiki: u128| NewExpert {
        expert_id: uuid(n),
        wiki_id: uuid(wiki),
        name: "Physik",
        domain_description: "Gebiet",
    };
    test.write(|tx| wiki_repo::create_expert_with_wiki(tx, &expert(1, 2)))
        .unwrap();
    // The second expert reuses the first wiki id, so the wiki insert fails after the expert row.
    assert!(test
        .write(|tx| wiki_repo::create_expert_with_wiki(tx, &expert(5, 2)))
        .is_err());
    assert_eq!(test.rows("expert"), 1);
}

#[test]
fn pages_are_found_by_title_and_link_to_each_other() {
    let (test, _) = seeded();
    let pendulum = read_both!(test, |db| wiki_repo::find_page(db, uuid(2), "Pendel")).unwrap();
    assert_eq!(pendulum, Some(page_id(PAGE)));
    assert_eq!(
        read_both!(test, |db| wiki_repo::find_page(db, uuid(2), "Unbekannt")).unwrap(),
        None
    );

    test.write(|tx| wiki_repo::add_page_link(tx, page_id(PAGE), page_id(FRAME)))
        .unwrap();
    test.write(|tx| wiki_repo::add_page_link(tx, page_id(PAGE), page_id(FRAME)))
        .unwrap();
    assert_eq!(
        read_both!(test, |db| wiki_repo::links_from(db, page_id(PAGE))).unwrap(),
        vec![page_id(FRAME)]
    );
    let key: String = test.one("SELECT id FROM page_link", &[]);
    let derived = brain_core::ids::derive_page_link_id(page_id(PAGE), page_id(FRAME));
    assert_eq!(key, derived.to_string(), "every device keys the link alike");
    let duplicate_title = NewPage {
        id: page_id(300),
        wiki_id: uuid(2),
        title: "Pendel",
        kind: PageKind::Concept,
    };
    assert!(test
        .write(|tx| wiki_repo::add_page(tx, &duplicate_title))
        .is_err());
}

// ---- append-only revisions ----

fn revision<'a>(
    id: u128,
    claim: u128,
    parent: Option<u128>,
    content: &'a Content,
    at_seconds: i64,
) -> NewRevision<'a> {
    NewRevision {
        id: uuid(id),
        claim_id: claim_id(claim),
        parent: parent.map(uuid),
        content,
        position: None,
        author: Author::Code {
            rule: "freshness".into(),
        },
        reason: "unit normalised",
        at: at(at_seconds),
    }
}

fn add_claim(test: &TestDb, version: SourceVersionId) {
    let proposal = integrated(
        version,
        draft(version, 100, Content::Structured(pendulum(0.5))),
        &[],
    );
    record(test, 1, &proposal).unwrap();
}

fn with_claim() -> (TestDb, SourceVersionId) {
    let (test, version) = seeded();
    add_claim(&test, version);
    (test, version)
}

#[test]
fn a_change_is_a_new_revision_pointing_at_its_parent() {
    let (test, _) = with_claim();
    let first = read_both!(test, |db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    let changed = Content::Structured(pendulum(0.6));
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &revision(2_000, 100, Some(1_001), &changed, 2_000_000),
        )
    })
    .unwrap();

    let all = read_both!(test, |db| wiki_repo::revisions(db, claim_id(100))).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0], first, "the first revision is untouched");
    assert_eq!(all[1].parent, Some(first.id));
    let current = read_both!(test, |db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(current.content, changed);
    assert_eq!(
        current.author,
        Author::Code {
            rule: "freshness".into()
        }
    );
    assert_eq!(current.reason, "unit normalised");
    assert_ne!(current.duplicate_key, first.duplicate_key);
}

#[test]
fn a_revision_must_name_an_existing_parent_of_the_same_claim() {
    let (test, version) = with_claim();
    let proposal = integrated(
        version,
        draft(version, 101, Content::Structured(pendulum_length())),
        &[],
    );
    record(&test, 2, &proposal).unwrap();
    let content = Content::Structured(pendulum(0.6));

    let missing = test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &revision(2_000, 100, Some(9_999), &content, 2_000_000),
        )
    });
    assert!(
        matches!(
            missing,
            Err(StoreError::NotFound {
                what: "parent revision",
                ..
            })
        ),
        "{missing:?}"
    );
    let foreign = test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &revision(2_001, 100, Some(1_002), &content, 2_000_000),
        )
    });
    assert!(
        matches!(foreign, Err(StoreError::Invalid { .. })),
        "{foreign:?}"
    );
    let orphan = test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &revision(2_002, 100, None, &content, 2_000_000),
        )
    });
    assert!(
        matches!(orphan, Err(StoreError::Invalid { .. })),
        "a claim with history needs a parent"
    );
    assert_eq!(test.rows("claim_revision"), 2);
}

#[test]
fn a_revision_keeps_the_class_of_its_claim() {
    let (test, _) = with_claim();
    let prose = Content::FreeText("anders".into());
    let result = test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &revision(2_000, 100, Some(1_001), &prose, 2_000_000),
        )
    });
    assert!(
        matches!(
            result,
            Err(StoreError::Invalid {
                field: "content",
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn history_cannot_be_rewritten_through_sql() {
    let (test, _) = with_claim();
    assert!(test
        .execute("UPDATE claim_revision SET reason = 'x'", &[])
        .is_err());
    assert!(test
        .execute("UPDATE structured_value SET subject = '{}'", &[])
        .is_err());
    assert!(test.execute("DELETE FROM claim_revision", &[]).is_err());
}

#[test]
fn renderings_are_machine_made_wordings_of_a_revision() {
    let (test, _) = with_claim();
    test.write(|tx| {
        wiki_repo::add_rendering(
            tx,
            &NewRendering {
                id: uuid(5_000),
                revision_id: uuid(1_001),
                text: "Die Masse beträgt 0,5 kg.",
                language: "de",
                model_record_id: Some("record-1"),
            },
        )
    })
    .unwrap();
    let found = read_both!(test, |db| wiki_repo::renderings(db, uuid(1_001))).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Die Masse beträgt 0,5 kg.");
    assert!(found[0].machine_made);
    assert_eq!(found[0].model_record_id.as_deref(), Some("record-1"));
}

// ---- status columns ----

#[test]
fn only_status_columns_change_and_the_history_stays() {
    let (test, _) = with_claim();
    test.write(|tx| wiki_repo::set_claim_status(tx, claim_id(100), ClaimStatus::Disagreeing))
        .unwrap();
    test.write(|tx| wiki_repo::set_evidence_status(tx, claim_id(100), EvidenceStatus::Contested))
        .unwrap();
    test.write(|tx| wiki_repo::set_recheck(tx, claim_id(100), true))
        .unwrap();
    test.write(|tx| wiki_repo::set_claim_status(tx, claim_id(100), ClaimStatus::Retired))
        .unwrap();

    let claim = test.read(|db| wiki_repo::claim(db, claim_id(100))).unwrap();
    assert_eq!(claim.status, ClaimStatus::Retired);
    assert_eq!(claim.evidence_status, Some(EvidenceStatus::Contested));
    assert!(claim.recheck);
    assert_eq!(
        test.read(|db| wiki_repo::revisions(db, claim_id(100)))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        test.read(|db| wiki_repo::quotes_of_claim(db, claim_id(100)))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_position_has_no_evidence_status() {
    let (test, version) = seeded();
    let proposal = integrated(version, free_text_position(version, 100), &[]);
    record(&test, 1, &proposal).unwrap();
    let claim = test.read(|db| wiki_repo::claim(db, claim_id(100))).unwrap();
    assert_eq!(
        (claim.kind, claim.evidence_status),
        (ClaimKind::Position, None)
    );
    let result = test.write(|tx| {
        wiki_repo::set_evidence_status(tx, claim_id(100), EvidenceStatus::Corroborated)
    });
    assert!(
        matches!(result, Err(StoreError::Validation(_))),
        "{result:?}"
    );
}

#[test]
fn an_unknown_claim_is_not_found() {
    let (test, _) = seeded();
    let result = read_both!(test, |db| wiki_repo::claim(db, claim_id(999)));
    assert!(
        matches!(result, Err(StoreError::NotFound { what: "claim", .. })),
        "{result:?}"
    );
    assert!(test
        .write(|tx| wiki_repo::set_claim_status(tx, claim_id(999), ClaimStatus::Retired))
        .is_err());
}

#[test]
fn structured_content_with_scope_and_qualifiers_reads_back_unchanged() {
    let (test, _) = with_claim();
    let mut rich = pendulum(0.6);
    rich.scope = vec![Atom::Surface("im Vakuum".into())];
    rich.qualifiers = vec![Atom::Version("2.0".into())];
    rich.position = Some(brain_core::claim::Position {
        holder: "Institut".into(),
        given_on: None,
    });
    let content = Content::Structured(rich);
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &revision(2_000, 100, Some(1_001), &content, 2_000_000),
        )
    })
    .unwrap();
    let read = read_both!(test, |db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(read.content, content);
}

// ---- quote evidence and checks (T063g) ----

fn stored_quote(test: &TestDb) -> wiki_repo::StoredQuote {
    match read_both!(test, |db| wiki_repo::quotes_of_claim(db, claim_id(100)))
        .unwrap()
        .remove(0)
    {
        wiki_repo::QuoteRef::Present(quote) => *quote,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_quote_reads_back_with_its_extraction_and_its_excerpt() {
    let (test, version) = with_claim();
    let quote = stored_quote(&test);
    let extraction = read_both!(test, |db| source_repo::extractions_of(db, version))
        .unwrap()
        .remove(0);
    assert_eq!(
        (quote.source_version, quote.source_extraction),
        (version, extraction.id)
    );
    assert_eq!(quote.excerpt.cut, ExcerptCut::Paragraph);
    assert_eq!(
        quote.excerpt.text, SOURCE_TEXT,
        "the paragraph, as extracted"
    );
    assert!(quote.excerpt.span.start() <= quote.normalized_span.start());
    assert!(quote.normalized_span.end() <= quote.excerpt.span.end());
    assert_eq!((quote.page, quote.location), (None, None));
}

fn check(result: CheckResult, seconds: i64) -> RecordedCheck {
    RecordedCheck {
        checked_at: at(seconds),
        checked_on_device: DEVICE.to_owned(),
        result,
    }
}

#[test]
fn quote_checks_are_appended_and_never_change() {
    let (test, _) = with_claim();
    let quote = stored_quote(&test);
    let missing = check(
        CheckResult::QuoteMissing {
            extraction: quote.source_extraction,
        },
        3_000,
    );
    let verified = check(
        CheckResult::Verified {
            extraction: quote.source_extraction,
        },
        2_000,
    );
    for (n, recorded) in [
        (1, &missing),
        (2, &verified),
        (3, &check(CheckResult::Unreachable, 4_000)),
    ] {
        let new = NewQuoteCheck {
            id: uuid(n),
            quote: quote.id,
            check: recorded,
            verifier_version: "quote-verify/1",
        };
        test.write(|tx| wiki_repo::add_quote_check(tx, &new))
            .unwrap();
    }
    let checks = read_both!(test, |db| wiki_repo::quote_checks(db, quote.id)).unwrap();
    assert_eq!(
        checks.iter().map(|c| c.outcome).collect::<Vec<_>>(),
        [
            CheckOutcome::Verified,
            CheckOutcome::QuoteMissing,
            CheckOutcome::Unreachable
        ],
        "oldest first"
    );
    assert_eq!(checks[0].observed_extraction, Some(quote.source_extraction));
    assert_eq!(
        (checks[2].observed_version, checks[2].observed_extraction),
        (None, None)
    );

    let again = test.write(|tx| {
        wiki_repo::add_quote_check(
            tx,
            &NewQuoteCheck {
                id: uuid(1),
                quote: quote.id,
                check: &verified,
                verifier_version: "v",
            },
        )
    });
    assert!(again.is_err(), "a check is never replaced");
    for sql in [
        "UPDATE quote_check SET outcome = 'verified'",
        "DELETE FROM quote_check",
    ] {
        assert!(test.execute(sql, &[]).is_err(), "{sql}");
    }
    assert_eq!(test.rows("quote_check"), 3);
}
