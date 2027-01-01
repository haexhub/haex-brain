//! Every writer of brain-store writes through the host's transaction, so haex-crdt stamps each row
//! it inserts or updates in a synchronised table (`haex_hlc_no_sync` set); a row written past it
//! would never synchronise (T063v, research R17). A claim update that changes nothing leaves the
//! row's HLC alone.

mod common;

use std::collections::BTreeSet;

use brain_core::actor::Actor;
use brain_core::claim::{ClaimStatus, EvidenceStatus};
use brain_core::conflict::{Certainty, Decision, Detector, Disagreement, Reason, Status};
use brain_core::credibility::Level;
use brain_core::ids::{BlobId, DisagreementId};
use brain_core::intake::Content;
use brain_core::model_identity::ModelIdentity;
use brain_core::ports::BlobPort;
use brain_core::ports_fakes::{FixedClock, MemoryBlobs};
use brain_core::recheck::{CheckResult, RecordedCheck};
use brain_store::archive_report;
use brain_store::db::Transactions;
use brain_store::disagreement_repo;
use brain_store::history_removal::{remove_permanently, OwnerRemoval, RemovalTarget};
use brain_store::model_repo;
use brain_store::source_repo::{self, NewFullCopy};
use brain_store::wiki_repo::{self, Author, NewQuoteCheck, NewRendering, NewRevision, QuoteRef};
use common::crdt::{synced_tables, HLC};
use common::fixtures::*;
use common::{test_db, TestDb, DEVICE};

/// Each row of `table` with its HLC.
fn clocks(test: &TestDb, table: &str) -> BTreeSet<(i64, Option<String>)> {
    test.all(&format!("SELECT rowid, {HLC} FROM {table}"), &[], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })
    .into_iter()
    .collect()
}

/// Runs `write` and checks that it left in each of `tables` a row that is new or carries a new
/// HLC, and that no row of these tables lacks one. Returns the tables, for the coverage check.
fn stamps<'t>(test: &TestDb, tables: &[&'t str], write: impl FnOnce()) -> Vec<&'t str> {
    let before: Vec<_> = tables.iter().map(|table| clocks(test, table)).collect();
    write();
    for (table, before) in tables.iter().zip(before) {
        let after = clocks(test, table);
        assert!(
            after.difference(&before).any(|(_, hlc)| hlc.is_some()),
            "{table}: the write stamped a row"
        );
        assert!(
            after.iter().all(|(_, hlc)| hlc.is_some()),
            "{table}: every row carries an HLC"
        );
    }
    tables.to_vec()
}

#[test]
fn every_writer_stamps_the_rows_it_writes_to_a_synchronised_table() {
    let test = test_db();
    let blobs = MemoryBlobs::new();
    let clock = FixedClock::new(at(2_000_000));
    let mut covered: BTreeSet<&str> = BTreeSet::new();

    covered.extend(stamps(&test, &["expert", "wiki", "page"], || {
        seed_wiki(&test)
    }));
    covered.extend(stamps(&test, &["page_name", "page_trash"], || {
        // Twice each: the first writes the row, the second changes it in place.
        for (title, trashed, time) in [("Fadenpendel", true, 1), ("Fadenpendel", false, 2)] {
            test.write(|tx| {
                wiki_repo::name_page(tx, page_id(PAGE), title, at(time))?;
                wiki_repo::set_trashed(tx, page_id(PAGE), trashed, at(time))
            })
            .unwrap();
        }
    }));
    covered.extend(stamps(&test, &["page_link"], || {
        test.write(|tx| wiki_repo::add_page_link(tx, page_id(PAGE), page_id(FRAME)))
            .unwrap()
    }));
    let source = add_kept_source(&test, 10, "file:notes.txt");
    covered.extend(stamps(&test, &["source"], || {
        test.write(|tx| source_repo::set_keep_full_copy(tx, source, false))
            .unwrap();
        test.write(|tx| source_repo::set_keep_full_copy(tx, source, true))
            .unwrap();
    }));
    covered.extend(stamps(&test, &["source"], || {
        test.write(|tx| {
            source_repo::set_license(tx, source, &unknown_license(), Some("LICENSE.txt"))
        })
        .unwrap()
    }));
    let mut version = None;
    covered.extend(stamps(
        &test,
        &["source_version", "source_extraction"],
        || {
            version = Some(add_version(&test, source, SOURCE_TEXT.as_bytes()));
        },
    ));
    let version = version.unwrap();
    let hash = blobs.put(SOURCE_TEXT.as_bytes()).unwrap();
    let (_, text) = blob_of(b"extracted text");
    covered.extend(stamps(
        &test,
        &["blob", "full_copy", "full_copy_extraction"],
        || {
            let (_, original) = blob_of(SOURCE_TEXT.as_bytes());
            let texts = [(extraction_of(version, SOURCE_TEXT), text.clone())];
            test.write(|tx| {
                source_repo::add_full_copy(
                    tx,
                    &NewFullCopy {
                        source_version: version,
                        original: &original,
                        texts: &texts,
                        requested_at: at(1_000),
                        made_on_device: DEVICE,
                    },
                )
            })
            .unwrap()
        },
    ));
    covered.extend(stamps(&test, &["archive_location_report"], || {
        test.write(|tx| archive_report::file_added(tx, DEVICE, &hash, "al/pha", &clock))
            .unwrap()
    }));
    covered.extend(stamps(&test, &["archive_location_report"], || {
        test.write(|tx| archive_report::refresh(tx, DEVICE, &FixedClock::new(at(2_000_100))))
            .unwrap();
    }));

    let first = claim_id(100);
    covered.extend(stamps(
        &test,
        &[
            "proposal",
            "claim",
            "claim_revision",
            "structured_value",
            "quote",
            "claim_quote",
            "claim_frame",
        ],
        || {
            let draft = with_frame(draft(version, 100, Content::Structured(pendulum(0.5))));
            record(&test, 1, &integrated(version, draft, &[])).unwrap();
        },
    ));
    covered.extend(stamps(&test, &["claim_derivation"], || {
        let mut derived = draft(version, 101, Content::Structured(pendulum_length()));
        derived.derived = true;
        derived.derived_from = vec![first];
        record(&test, 2, &integrated(version, derived, &[])).unwrap();
    }));
    let earlier = test
        .read(|db| wiki_repo::current_revision(db, first))
        .unwrap()
        .unwrap()
        .id;
    covered.extend(stamps(
        &test,
        &["claim_revision", "structured_value"],
        || {
            let content = Content::Structured(pendulum(0.6));
            test.write(|tx| {
                wiki_repo::append_revision(
                    tx,
                    units(),
                    &NewRevision {
                        id: uuid(9_000),
                        claim_id: first,
                        parent: Some(earlier),
                        content: &content,
                        position: None,
                        author: Author::Code {
                            rule: "edit".into(),
                        },
                        reason: "edit",
                        at: at(2_000_000),
                    },
                )
            })
            .unwrap()
        },
    ));
    covered.extend(stamps(&test, &["rendering"], || {
        let rendering = NewRendering {
            id: uuid(9_100),
            revision_id: uuid(9_000),
            text: "Die Masse beträgt 0,6 kg.",
            language: "de",
            model_record_id: None,
        };
        test.write(|tx| wiki_repo::add_rendering(tx, &rendering))
            .unwrap()
    }));
    covered.extend(stamps(&test, &["claim"], || {
        test.write(|tx| wiki_repo::set_claim_status(tx, first, ClaimStatus::Disagreeing))
            .unwrap()
    }));
    covered.extend(stamps(&test, &["claim"], || {
        test.write(|tx| wiki_repo::set_evidence_status(tx, first, EvidenceStatus::Contested))
            .unwrap()
    }));
    covered.extend(stamps(&test, &["claim"], || {
        test.write(|tx| wiki_repo::set_recheck(tx, first, true))
            .unwrap()
    }));
    let disputed = add_free_text_claim(&test, version, 150, "Ein leichtes Gerät.");
    let mut dispute = Disagreement {
        id: DisagreementId::between(first, disputed),
        claims: [first.min(disputed), first.max(disputed)],
        reason: Reason::Unclear,
        certainty: Certainty::Possible,
        detector: Detector::StructuredRule,
        detected_at: at(2_000_100),
        status: Status::Open,
    };
    covered.extend(stamps(&test, &["disagreement", "claim"], || {
        test.write(|tx| disagreement_repo::add_disagreement(tx, &dispute))
            .unwrap()
    }));
    covered.extend(stamps(
        &test,
        &[
            "disagreement_settlement",
            "user_position",
            "user_position_claim",
        ],
        || {
            let own = Decision::OwnPosition("Beides gilt.".into());
            dispute
                .decide(&Actor::User, own, "geprüft", at(2_000_150))
                .unwrap();
            test.write(|tx| disagreement_repo::save_settlement(tx, &dispute, uuid(9_150)))
                .unwrap()
        },
    ));
    covered.extend(stamps(
        &test,
        &["model_identity", "model_record", "model_record_input"],
        || {
            let record = model_repo::ModelRecord {
                id: uuid(9_170),
                actor: Actor::User,
                purpose: "read_structure".into(),
                identity: ModelIdentity::new("qwen", "3-8b", "f", "s").unwrap(),
                settings: serde_json::json!({}),
                input_fingerprint: BlobId::of(b"input"),
                made_from: [RemovalTarget::ClaimRevision(uuid(9_000))].into(),
                output: "x".into(),
                at: at(2_000_170),
            };
            test.write(|tx| model_repo::add_model_record(tx, &record))
                .unwrap()
        },
    ));
    covered.extend(stamps(&test, &["quote_check"], || {
        let quote = match test
            .read(|db| wiki_repo::quotes_of_claim(db, first))
            .unwrap()
            .remove(0)
        {
            QuoteRef::Present(quote) => *quote,
            other => panic!("{other:?}"),
        };
        let check = RecordedCheck {
            checked_at: at(2_000_200),
            checked_on_device: DEVICE.to_owned(),
            result: CheckResult::Unreachable,
        };
        let new = NewQuoteCheck {
            id: uuid(9_200),
            quote: quote.id,
            check: &check,
            verifier_version: "quote-verify/1",
        };
        test.write(|tx| wiki_repo::add_quote_check(tx, &new))
            .unwrap()
    }));
    let other = add_source(&test, 11, "file:report.txt");
    covered.extend(stamps(&test, &["credibility_rating", "relies_on"], || {
        let rating = user_rating(Level::High, "checked by hand", 300);
        test.write(|tx| source_repo::add_rating(tx, uuid(9_300), source, &rating))
            .unwrap();
        test.write(|tx| source_repo::add_relies_on(tx, other, source))
            .unwrap();
    }));

    let owner = OwnerRemoval {
        actor: &Actor::User,
        reason: "personal data",
        at: at(3_000_000),
    };
    covered.extend(stamps(
        &test,
        &["removed_content", "proposal_payload_removal", "proposal"],
        || {
            remove_permanently(
                &test,
                &blobs,
                DEVICE,
                &owner,
                RemovalTarget::ClaimRevision(earlier),
            )
            .unwrap();
        },
    ));
    covered.extend(stamps(
        &test,
        &[
            "removed_content",
            "removed_content_blob",
            "archive_location_report",
        ],
        || {
            remove_permanently(
                &test,
                &blobs,
                DEVICE,
                &owner,
                RemovalTarget::SourceVersion(version),
            )
            .unwrap();
        },
    ));

    let all: BTreeSet<String> = synced_tables().into_iter().collect();
    let covered: BTreeSet<String> = covered.into_iter().map(str::to_owned).collect();
    let not_yet_written: BTreeSet<String> = [
        "page_version",
        "page_version_claim_ref",
        "page_version_link",
        "page_version_parent",
        "page_version_property",
        "page_version_tag",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(
        covered,
        all.difference(&not_yet_written).cloned().collect(),
        "the walk reaches every synchronised table that has a writer"
    );
    for table in &all {
        assert_eq!(
            test.count(
                &format!("SELECT count(*) FROM {table} WHERE {HLC} IS NULL"),
                &[]
            ),
            0,
            "{table}"
        );
    }
}

#[test]
fn a_claim_update_that_changes_nothing_keeps_the_row_hlc() {
    let (test, version) = seeded();
    let claim = add_structured_claim(&test, version, 100, 0.5);
    let hlc = |test: &TestDb| -> String {
        test.one(
            &format!("SELECT {HLC} FROM claim WHERE id = ?1"),
            &[&claim.to_string()],
        )
    };
    test.write(|tx| wiki_repo::set_recheck(tx, claim, true))
        .unwrap();
    let marked = hlc(&test);

    test.write(|tx| wiki_repo::set_recheck(tx, claim, true))
        .unwrap();
    test.write(|tx| wiki_repo::set_claim_status(tx, claim, ClaimStatus::Integrated))
        .unwrap();
    assert_eq!(hlc(&test), marked, "a repeated mark is no change");

    test.write(|tx| wiki_repo::set_recheck(tx, claim, false))
        .unwrap();
    assert_ne!(hlc(&test), marked, "a real change is stamped");
    assert!(test
        .write(|tx| wiki_repo::set_recheck(tx, claim_id(999), true))
        .is_err());
}
