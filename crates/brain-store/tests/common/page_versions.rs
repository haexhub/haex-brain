//! Writing page versions the way the facade does, for the tests of Story 10.

#![allow(dead_code)]

use brain_core::ids::{PageId, PageVersionId};
use brain_core::page_text::parse;
use brain_core::ports::Timestamp;
use brain_store::db::Transactions;
use brain_store::wiki_repo::{
    self, Author, NewExpert, NewPage, NewPageVersion, PageKind, StoredPageVersion,
};
use brain_store::StoreError;

use super::fixtures::{at, uuid, vocabulary};
use super::{test_db, TestDb};

/// An expert with its wiki (id 2) and no page.
pub fn wiki() -> TestDb {
    let test = test_db();
    add_wiki(&test, 1, 2, "Physik");
    test
}

pub fn add_wiki(test: &TestDb, expert: u128, wiki: u128, name: &str) {
    test.write(|tx| {
        wiki_repo::create_expert_with_wiki(
            tx,
            &NewExpert {
                expert_id: uuid(expert),
                wiki_id: uuid(wiki),
                name,
                domain_description: "x",
            },
        )
    })
    .unwrap();
}

/// A page whose id derives from its title, as `[[Title]]` links resolve it.
pub fn add(test: &TestDb, wiki: u128, title: &str) -> PageId {
    let id = PageId::derive(uuid(wiki), title);
    test.write(|tx| {
        wiki_repo::add_page(
            tx,
            &NewPage {
                id,
                wiki_id: uuid(wiki),
                title,
                kind: PageKind::Concept,
            },
        )
    })
    .unwrap();
    id
}

pub fn version_id(n: u128) -> PageVersionId {
    PageVersionId::from_uuid(uuid(n))
}

/// Parses `text` and appends it as version `n` of `page`, a child of the versions `parents`.
pub fn save(
    test: &TestDb,
    page: PageId,
    n: u128,
    parents: &[u128],
    text: &str,
) -> Result<(), StoreError> {
    save_at(test, page, n, parents, text, at(1_000_000 + n as i64))
}

pub fn save_at(
    test: &TestDb,
    page: PageId,
    n: u128,
    parents: &[u128],
    text: &str,
    at: Timestamp,
) -> Result<(), StoreError> {
    let rules = &vocabulary().language("de").unwrap().sentences;
    let parsed = parse(text, rules).unwrap();
    let parents: Vec<PageVersionId> = parents.iter().copied().map(version_id).collect();
    test.write(|tx| {
        wiki_repo::append_page_version(
            tx,
            &NewPageVersion {
                id: version_id(n),
                page_id: page,
                parents: &parents,
                text,
                parsed: &parsed,
                author: Author::User,
                reason: "edit",
                at,
            },
        )
    })
}

/// The ids of the heads of a page, newest first.
pub fn heads(test: &TestDb, page: PageId) -> Vec<PageVersionId> {
    let heads = test.read(|db| wiki_repo::heads(db, page)).unwrap();
    heads.into_iter().map(|version| version.id).collect()
}

pub fn versions(test: &TestDb, page: PageId) -> Vec<StoredPageVersion> {
    test.read(|db| wiki_repo::page_versions(db, page)).unwrap()
}
