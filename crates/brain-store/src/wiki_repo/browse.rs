//! Reading the wiki as a whole: experts by name, the pages of a wiki and the links that reach a
//! page, the claims of a page, a claim's frames, the claims that cite a quote and one quote by id.
//! Every list comes in a fixed order, so the same database always reads the same.

use brain_core::claim::Claim;
use brain_core::ids::{ClaimId, PageId, QuoteId};
use brain_core::intake::FrameLink;
use rusqlite::{params, Row};
use uuid::Uuid;

use super::draft::basis_from;
use super::page_state::{PAGE_COLUMNS, TRASHED};
use super::quotes::{quote_ref, QuoteRef};
use super::{claim_from, PageKind, CLAIM_COLUMNS};
use crate::codec::{parse_enum, uuid};
use crate::db::Query;
use crate::error::{not_found, StoreError, StoreResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredExpert {
    pub id: Uuid,
    pub wiki_id: Uuid,
    pub name: String,
    pub domain_description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPage {
    pub id: PageId,
    pub wiki_id: Uuid,
    /// The title it has now; a page that was renamed was created with another one (FR-115).
    pub title: String,
    pub kind: PageKind,
    /// In the trash (FR-116): not listed or found anywhere, but still readable by its id.
    pub trashed: bool,
}

fn expert_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<StoredExpert>> {
    let (id, wiki): (String, String) = (row.get(0)?, row.get(1)?);
    let (name, domain_description) = (row.get(2)?, row.get(3)?);
    Ok((|| {
        Ok(StoredExpert {
            id: uuid("expert id", &id)?,
            wiki_id: uuid("wiki id", &wiki)?,
            name,
            domain_description,
        })
    })())
}

const EXPERT_QUERY: &str = "SELECT e.id, w.id, e.name, e.domain_description
     FROM expert e JOIN wiki w ON w.expert_id = e.id";

/// Every expert with its wiki, by name and then id.
pub fn experts(db: &mut impl Query) -> StoreResult<Vec<StoredExpert>> {
    db.query_map(
        &format!("{EXPERT_QUERY} ORDER BY e.name, e.id"),
        &[],
        expert_from,
    )?
    .into_iter()
    .collect()
}

/// The expert with exactly this name, the smallest id when several share it.
pub fn find_expert(db: &mut impl Query, name: &str) -> StoreResult<Option<StoredExpert>> {
    db.query_row(
        &format!("{EXPERT_QUERY} WHERE e.name = ?1 ORDER BY e.id LIMIT 1"),
        &[&name],
        expert_from,
    )?
    .transpose()
}

pub(super) fn page_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<StoredPage>> {
    let (id, wiki, title, kind): (String, String, String, String) =
        (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
    let trashed = row.get(4)?;
    Ok((|| {
        Ok(StoredPage {
            id: PageId::from_uuid(uuid("page id", &id)?),
            wiki_id: uuid("wiki id", &wiki)?,
            title,
            kind: parse_enum("page kind", &kind)?,
            trashed,
        })
    })())
}

/// The page with this id, in the trash or not.
pub fn page(db: &mut impl Query, id: PageId) -> StoreResult<StoredPage> {
    db.query_row(
        &format!("SELECT {PAGE_COLUMNS} FROM page p WHERE p.id = ?1"),
        &[&id.to_string()],
        page_from,
    )?
    .ok_or_else(|| not_found("page", id))?
}

/// The pages of a wiki that are not in the trash, by title and then id.
pub fn pages_of_wiki(db: &mut impl Query, wiki_id: Uuid) -> StoreResult<Vec<StoredPage>> {
    db.query_map(
        &format!(
            "SELECT {PAGE_COLUMNS} FROM page p WHERE p.wiki_id = ?1 AND p.id NOT IN {TRASHED}
             ORDER BY current_title, p.id"
        ),
        &[&wiki_id.to_string()],
        page_from,
    )?
    .into_iter()
    .collect()
}

/// How many links reach the page: from other pages (structurally or in the text of one of their
/// heads, a page counted once), and from claims that name it as their frame.
/// A page in the trash and its claims link to none.
pub fn inbound_links(db: &mut impl Query, page: PageId) -> StoreResult<usize> {
    let frames: i64 = db
        .query_row(
            &format!(
                "SELECT count(*) FROM claim_frame f JOIN claim c ON c.id = f.claim_id
                 WHERE f.frame_id = ?1 AND c.page_id NOT IN {TRASHED}"
            ),
            &[&page.to_string()],
            |row| row.get(0),
        )?
        .unwrap_or(0);
    let frames = usize::try_from(frames).map_err(|_| StoreError::Corrupt {
        field: "inbound links",
        reason: "a count is negative".into(),
    })?;
    Ok(super::backlinks(db, page)?.len() + frames)
}

/// The claim headers of a page in every status, by id.
pub fn claims_of_page(db: &mut impl Query, page: PageId) -> StoreResult<Vec<Claim>> {
    db.query_map(
        &format!("SELECT {CLAIM_COLUMNS} FROM claim WHERE page_id = ?1 ORDER BY id"),
        &[&page.to_string()],
        claim_from,
    )?
    .into_iter()
    .collect()
}

/// The frames a claim names (FR-068), by frame id.
pub fn frames_of_claim(db: &mut impl Query, claim: ClaimId) -> StoreResult<Vec<FrameLink>> {
    let rows = db.query_map(
        "SELECT frame_id, basis FROM claim_frame WHERE claim_id = ?1 ORDER BY frame_id",
        &[&claim.to_string()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    rows.into_iter()
        .map(|(frame, basis)| {
            Ok(FrameLink {
                frame: PageId::from_uuid(uuid("frame id", &frame)?),
                basis: basis_from(&basis)?,
            })
        })
        .collect()
}

/// The claims that cite a quote, by id.
pub fn claims_citing_quote(db: &mut impl Query, quote: QuoteId) -> StoreResult<Vec<ClaimId>> {
    db.query_map(
        "SELECT claim_id FROM claim_quote WHERE quote_id = ?1 ORDER BY claim_id",
        params![quote.to_string()],
        |row| row.get::<_, String>(0),
    )?
    .iter()
    .map(|id| Ok(ClaimId::from_uuid(uuid("claim id", id)?)))
    .collect()
}

/// One quote: present, or permanently removed (FR-061); an id that was never stored is not found.
pub fn quote(db: &mut impl Query, id: QuoteId) -> StoreResult<QuoteRef> {
    quote_ref(db, &id.to_string())?.ok_or_else(|| not_found("quote", id))
}
