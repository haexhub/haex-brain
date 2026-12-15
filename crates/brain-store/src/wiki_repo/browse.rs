//! Reading the wiki as a whole: experts by name, the pages of a wiki and the links that reach a
//! page, the claims of a page, a claim's frames, the claims that cite a quote and one quote by id.
//! Every list comes in a fixed order, so the same database always reads the same.

use brain_core::claim::Claim;
use brain_core::ids::{ClaimId, PageId, QuoteId};
use brain_core::intake::{FrameBasis, FrameLink};
use rusqlite::{params, Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::quotes::{read_quote, QuoteRef};
use super::{claim_from, PageKind, CLAIM_COLUMNS};
use crate::codec::{parse_enum, uuid};
use crate::error::{not_found, StoreError, StoreResult};
use crate::history_removal::removal_marker;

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
    pub title: String,
    pub kind: PageKind,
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
pub fn experts(conn: &Connection) -> StoreResult<Vec<StoredExpert>> {
    let mut stmt = conn.prepare(&format!("{EXPERT_QUERY} ORDER BY e.name, e.id"))?;
    let rows = stmt.query_map([], expert_from)?;
    rows.map(|row| row?).collect()
}

/// The expert with exactly this name, the smallest id when several share it.
pub fn find_expert(conn: &Connection, name: &str) -> StoreResult<Option<StoredExpert>> {
    conn.query_row(
        &format!("{EXPERT_QUERY} WHERE e.name = ?1 ORDER BY e.id LIMIT 1"),
        [name],
        expert_from,
    )
    .optional()?
    .transpose()
}

fn page_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<StoredPage>> {
    let (id, wiki, title, kind): (String, String, String, String) =
        (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
    Ok((|| {
        Ok(StoredPage {
            id: PageId::from_uuid(uuid("page id", &id)?),
            wiki_id: uuid("wiki id", &wiki)?,
            title,
            kind: parse_enum("page kind", &kind)?,
        })
    })())
}

pub fn page(conn: &Connection, id: PageId) -> StoreResult<StoredPage> {
    conn.query_row(
        "SELECT id, wiki_id, title, kind FROM page WHERE id = ?1",
        [id.to_string()],
        page_from,
    )
    .optional()?
    .ok_or_else(|| not_found("page", id))?
}

/// The pages of a wiki, by title and then id.
pub fn pages_of_wiki(conn: &Connection, wiki_id: Uuid) -> StoreResult<Vec<StoredPage>> {
    let mut stmt = conn.prepare(
        "SELECT id, wiki_id, title, kind FROM page WHERE wiki_id = ?1 ORDER BY title, id",
    )?;
    let rows = stmt.query_map([wiki_id.to_string()], page_from)?;
    rows.map(|row| row?).collect()
}

/// How many links reach the page: from other pages, and from claims that name it as their frame.
pub fn inbound_links(conn: &Connection, page: PageId) -> StoreResult<usize> {
    let count: i64 = conn.query_row(
        "SELECT (SELECT count(*) FROM page_link WHERE to_page = ?1 AND from_page <> ?1)
              + (SELECT count(*) FROM claim_frame WHERE frame_id = ?1)",
        [page.to_string()],
        |row| row.get(0),
    )?;
    usize::try_from(count).map_err(|_| StoreError::Corrupt {
        field: "inbound links",
        reason: "a count is negative".into(),
    })
}

/// The claim headers of a page in every status, by id.
pub fn claims_of_page(conn: &Connection, page: PageId) -> StoreResult<Vec<Claim>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {CLAIM_COLUMNS} FROM claim WHERE page_id = ?1 ORDER BY id"
    ))?;
    let rows = stmt.query_map([page.to_string()], claim_from)?;
    rows.map(|row| row?).collect()
}

/// The frames a claim names (FR-068), by frame id.
pub fn frames_of_claim(conn: &Connection, claim: ClaimId) -> StoreResult<Vec<FrameLink>> {
    let mut stmt = conn
        .prepare("SELECT frame_id, basis FROM claim_frame WHERE claim_id = ?1 ORDER BY frame_id")?;
    let rows = stmt.query_map([claim.to_string()], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    rows.map(|row| {
        let (frame, basis) = row?;
        let basis = match basis.as_str() {
            "stated_by_source" => FrameBasis::StatedBySource,
            "inferred" => FrameBasis::Inferred,
            other => {
                return Err(StoreError::Corrupt {
                    field: "claim_frame.basis",
                    reason: format!("{other:?} is no frame basis"),
                })
            }
        };
        Ok(FrameLink {
            frame: PageId::from_uuid(uuid("frame id", &frame)?),
            basis,
        })
    })
    .collect()
}

/// The claims that cite a quote, by id.
pub fn claims_citing_quote(conn: &Connection, quote: QuoteId) -> StoreResult<Vec<ClaimId>> {
    let mut stmt =
        conn.prepare("SELECT claim_id FROM claim_quote WHERE quote_id = ?1 ORDER BY claim_id")?;
    let rows = stmt.query_map(params![quote.to_string()], |row| row.get::<_, String>(0))?;
    rows.map(|row| Ok(ClaimId::from_uuid(uuid("claim id", &row?)?)))
        .collect()
}

/// One quote: present, or permanently removed (FR-061); an id that was never stored is not found.
pub fn quote(conn: &Connection, id: QuoteId) -> StoreResult<QuoteRef> {
    let text = id.to_string();
    if let Some(quote) = read_quote(conn, &text)? {
        return Ok(QuoteRef::Present(Box::new(quote)));
    }
    match removal_marker(conn, &text)? {
        Some(marker) => Ok(QuoteRef::Removed(marker)),
        None => Err(not_found("quote", id)),
    }
}
