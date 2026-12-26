//! Opinions that are taken in, supported and corrected, and the drafts their proposals keep.

#![allow(dead_code)]

use brain_core::claim::Position;
use brain_core::ids::SourceVersionId;
use brain_core::intake::Content;
use brain_store::db::Transactions;
use brain_store::wiki_repo;
use uuid::Uuid;

use super::fixtures::*;
use super::TestDb;

/// An opinion with these words and this holder, taken in as proposal `n`: a new claim, or support
/// for the one that says the same.
pub fn add_opinion(
    test: &TestDb,
    version: SourceVersionId,
    n: u128,
    text: &str,
    holder: &str,
) -> wiki_repo::Recorded {
    let mut draft = free_text_position(version, n);
    draft.content = Content::FreeText(text.to_owned());
    draft.position = Some(held_by(holder));
    let existing = test
        .read(|db| wiki_repo::existing_claims(db, uuid(2)))
        .unwrap();
    record(test, n, &integrated(version, draft, &existing)).unwrap()
}

/// Corrects claim `claim` to these words and this holder; the id of the revision it replaced.
pub fn correct_opinion(test: &TestDb, claim: u128, n: u128, text: &str, holder: &str) -> Uuid {
    correct_to(test, claim, n, text, &held_by(holder))
}

pub fn correct_to(test: &TestDb, claim: u128, n: u128, text: &str, position: &Position) -> Uuid {
    let claim_id = claim_id(claim);
    let replaced = test
        .read(|db| wiki_repo::current_revision(db, claim_id))
        .unwrap()
        .unwrap()
        .id;
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &wiki_repo::NewRevision {
                id: uuid(n),
                claim_id,
                parent: Some(replaced),
                content: &Content::FreeText(text.to_owned()),
                position: Some(position),
                author: wiki_repo::Author::User,
                reason: "corrected",
                at: at(2_000_000 + n as i64),
            },
        )
    })
    .unwrap();
    replaced
}

fn held_by(holder: &str) -> Position {
    Position {
        holder: holder.to_owned(),
        given_on: None,
    }
}

/// Whether proposal `n` still has its draft.
pub fn has_draft(test: &TestDb, n: u128) -> bool {
    let draft: String = test.one(
        "SELECT claim_draft FROM proposal WHERE id = ?1",
        &[&uuid(n).to_string()],
    );
    draft != "{}"
}
