//! Permanent removal of a page version (T151, FR-061): an earlier version is scrubbed and its
//! derived rows go, while the version and its parent rows stay as ancestry; the current head and
//! the heads of a conflict cannot be removed; a reference to a removed version reads "removed".

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::PageId;
use brain_core::ports_fakes::MemoryBlobs;
use brain_store::db::Transactions;
use brain_store::history_removal::{
    dangling_references, remove_permanently, resolve, OwnerRemoval, Reference, RemovalTarget,
    RemovedKind,
};
use brain_store::wiki_repo::{self, Author};
use brain_store::StoreError;
use common::fixtures::*;
use common::page_versions::{heads, save, version_id};
use common::{read_both, TestDb, DEVICE};

const CLAIM: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e5f";

/// A page with the history 1 <- 2 <- 3: version 1 holds a tag, a link and a claim reference.
fn history() -> (TestDb, PageId) {
    let test = common::test_db();
    seed_wiki(&test);
    let page = page_id(PAGE);
    let first =
        format!("---\nstatus: entwurf\n---\nAlt #alt mit [[Ziel]] und {{{{claim:{CLAIM}}}}}.");
    save(&test, page, 1, &[], &first).unwrap();
    save(&test, page, 2, &[1], "Zweite #neu mit [[Ziel]].").unwrap();
    save(&test, page, 3, &[2], "Dritte Fassung.").unwrap();
    (test, page)
}

fn owner(reason: &str) -> OwnerRemoval<'_> {
    OwnerRemoval {
        actor: &Actor::User,
        reason,
        at: at(3_000_000),
    }
}

fn remove(test: &TestDb, n: u128) -> Result<(), StoreError> {
    remove_permanently(
        test,
        &MemoryBlobs::new(),
        DEVICE,
        &owner("on request"),
        RemovalTarget::PageVersion(version_id(n)),
    )
    .map(|_| ())
}

fn derived_rows(test: &TestDb, n: u128) -> i64 {
    ["link", "claim_ref", "tag", "property"]
        .iter()
        .map(|table| {
            test.count(
                &format!("SELECT count(*) FROM page_version_{table} WHERE version_id = ?1"),
                &[&uuid(n).to_string()],
            )
        })
        .sum()
}

#[test]
fn an_earlier_version_is_scrubbed_loses_its_derived_rows_and_keeps_its_ancestry() {
    let (test, page) = history();
    assert!(derived_rows(&test, 1) >= 4);
    let others = derived_rows(&test, 2);

    remove(&test, 1).unwrap();

    let stored = test
        .read(|db| wiki_repo::page_version(db, version_id(1)))
        .unwrap();
    assert_eq!(stored.text, None);
    assert_eq!(
        stored.author,
        Author::Code {
            rule: "removed".into()
        }
    );
    assert_eq!(stored.reason, "removed");
    assert_eq!(derived_rows(&test, 1), 0);
    assert_eq!(
        derived_rows(&test, 2),
        others,
        "another version keeps its rows"
    );
    assert_eq!(test.rows("page_version"), 3, "no version is deleted");
    assert_eq!(
        test.rows("page_version_parent"),
        2,
        "no parent row is deleted"
    );
    assert_eq!(heads(&test, page), vec![version_id(3)]);
    let marker: (String, String) = test.row(
        "SELECT kind, reason FROM removed_content WHERE id = ?1",
        &[&uuid(1).to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    );
    assert_eq!(marker, ("page_version".into(), "on request".into()));
}

#[test]
fn a_reference_to_a_removed_version_reads_removed() {
    let (test, _) = history();
    let id = uuid(1).to_string();
    let before = read_both!(test, |db| resolve(db, RemovedKind::PageVersion, &id)
        .unwrap());
    assert_eq!(before, Reference::Present);

    remove(&test, 1).unwrap();

    let after = read_both!(test, |db| resolve(db, RemovedKind::PageVersion, &id)
        .unwrap());
    assert!(matches!(after, Reference::Removed(marker) if marker.reason == "on request"));
    let dangling = test.read(|db| dangling_references(db)).unwrap();
    assert!(dangling.is_empty(), "{dangling:?}");
}

#[test]
fn the_current_head_cannot_be_removed() {
    let (test, _) = history();

    let error = remove(&test, 3).unwrap_err();

    assert!(
        matches!(
            error,
            StoreError::Invalid {
                field: "target",
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(test.rows("removed_content"), 0);
    let kept = test
        .read(|db| wiki_repo::page_version(db, version_id(3)))
        .unwrap();
    assert_eq!(kept.text.as_deref(), Some("Dritte Fassung."));
}

#[test]
fn the_heads_of_a_conflict_cannot_be_removed_until_a_merge_names_them() {
    let (test, page) = history();
    save(&test, page, 4, &[3], "Zweig A.").unwrap();
    save(&test, page, 5, &[3], "Zweig B.").unwrap();

    for head in [4, 5] {
        let error = remove(&test, head).unwrap_err();
        assert!(
            matches!(
                error,
                StoreError::Invalid {
                    field: "target",
                    ..
                }
            ),
            "{error}"
        );
    }
    assert_eq!(test.rows("removed_content"), 0);

    save(&test, page, 6, &[4, 5], "Zusammengeführt.").unwrap();
    remove(&test, 4).unwrap();
    assert_eq!(heads(&test, page), vec![version_id(6)]);
    assert_eq!(derived_rows(&test, 4), 0);
}

#[test]
fn a_version_is_removed_once_and_an_unknown_one_is_refused() {
    let (test, _) = history();
    remove(&test, 1).unwrap();

    let again = remove(&test, 1).unwrap_err();
    assert!(matches!(again, StoreError::Removed { .. }), "{again}");
    let unknown = remove(&test, 99).unwrap_err();
    assert!(matches!(unknown, StoreError::NotFound { .. }), "{unknown}");
    assert_eq!(test.rows("removed_content"), 1);
}

#[test]
fn only_the_user_removes_a_version_and_a_removal_needs_a_reason() {
    let (test, _) = history();
    let assistant = Actor::Assistant {
        model_identity_id: brain_core::ids::ModelIdentityId::from_uuid(uuid(77)),
    };
    let agent = Actor::agent("helper", AccessLevel::ReadPropose).unwrap();
    for actor in [&assistant, &agent] {
        let request = OwnerRemoval {
            actor,
            reason: "on request",
            at: at(3_000_000),
        };
        let error = remove_permanently(
            &test,
            &MemoryBlobs::new(),
            DEVICE,
            &request,
            RemovalTarget::PageVersion(version_id(1)),
        )
        .unwrap_err();
        assert!(matches!(error, StoreError::NotOwner), "{error}");
    }
    let blank = remove_permanently(
        &test,
        &MemoryBlobs::new(),
        DEVICE,
        &owner("  "),
        RemovalTarget::PageVersion(version_id(1)),
    )
    .unwrap_err();
    assert!(
        matches!(
            blank,
            StoreError::Invalid {
                field: "reason",
                ..
            }
        ),
        "{blank}"
    );
    assert_eq!(test.rows("removed_content"), 0);
}
