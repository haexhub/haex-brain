//! Experts, wikis, pages and claims over a connection (data-model.md, "Wiki structure").
//!
//! History is append-only: a claim's content lives in revisions that point at their parent, and
//! only the status columns of a claim change in place. Every function takes `&Connection`, so it
//! also runs inside a transaction the caller owns; the one entry point that opens its own is
//! [`record_decision`], which writes everything of one intake decision atomically.

mod browse;
mod intake;
mod quote_checks;
mod quotes;
mod revisions;

use brain_core::claim::{
    Claim, ClaimClass, ClaimKind, ClaimStatus, ClaimType, EvidenceStatus, FactRelease,
};
use brain_core::ids::{derive_page_link_id, ClaimId, PageId};
use brain_core::intake::ExistingClaim;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::codec::{enum_text, optional_timestamp, parse_enum, uuid};
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;

pub use browse::{
    claims_citing_quote, claims_of_page, experts, find_expert, frames_of_claim, inbound_links,
    page, pages_of_wiki, quote, StoredExpert, StoredPage,
};
pub use intake::{proposals, record_decision, IntakeRecord, MadeBy, Recorded, StoredProposal};
pub use quote_checks::{add_quote_check, quote_checks, NewQuoteCheck, StoredQuoteCheck};
pub use quotes::{
    quotes_of_claim, quotes_of_source, QuoteEvidence, QuoteRef, StoredExcerpt, StoredQuote,
};
pub use revisions::{
    add_rendering, append_revision, current_revision, lookup_key, renderings, revisions, Author,
    NewRendering, NewRevision, StoredRendering, StoredRevision,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageKind {
    Concept,
    Frame,
    Definition,
    Overview,
}

#[derive(Debug, Clone)]
pub struct NewExpert<'a> {
    pub expert_id: Uuid,
    pub wiki_id: Uuid,
    pub name: &'a str,
    pub domain_description: &'a str,
}

#[derive(Debug, Clone)]
pub struct NewPage<'a> {
    pub id: PageId,
    pub wiki_id: Uuid,
    pub title: &'a str,
    pub kind: PageKind,
}

/// Creates an expert together with its one wiki, in one transaction (FR-001). Other experts and
/// their wikis are not touched.
pub fn create_expert_with_wiki(conn: &mut Connection, expert: &NewExpert<'_>) -> StoreResult<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO expert (id, name, domain_description) VALUES (?1, ?2, ?3)",
        params![
            expert.expert_id.to_string(),
            expert.name,
            expert.domain_description
        ],
    )?;
    tx.execute(
        "INSERT INTO wiki (id, expert_id) VALUES (?1, ?2)",
        params![expert.wiki_id.to_string(), expert.expert_id.to_string()],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn wiki_of_expert(conn: &Connection, expert_id: Uuid) -> StoreResult<Uuid> {
    let wiki: Option<String> = conn
        .query_row(
            "SELECT id FROM wiki WHERE expert_id = ?1",
            [expert_id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    wiki.ok_or_else(|| not_found("wiki of expert", expert_id))
        .and_then(|id| uuid("wiki id", &id))
}

pub fn add_page(conn: &Connection, page: &NewPage<'_>) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO page (id, origin_id, wiki_id, title, kind) VALUES (?1, ?1, ?2, ?3, ?4)",
        params![
            page.id.to_string(),
            page.wiki_id.to_string(),
            page.title,
            enum_text(&page.kind)
        ],
    )?;
    Ok(())
}

/// The page of a wiki with this title, which is how `[[Title]]` links resolve.
pub fn find_page(conn: &Connection, wiki_id: Uuid, title: &str) -> StoreResult<Option<PageId>> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM page WHERE wiki_id = ?1 AND title = ?2",
            params![wiki_id.to_string(), title],
            |row| row.get(0),
        )
        .optional()?;
    found
        .map(|id| uuid("page id", &id).map(PageId::from_uuid))
        .transpose()
}

/// Records a link between pages; recording it again changes nothing.
pub fn add_page_link(conn: &Connection, from: PageId, to: PageId) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO page_link (id, from_page, to_page) VALUES (?1, ?2, ?3)
         ON CONFLICT (from_page, to_page) DO NOTHING",
        [
            derive_page_link_id(from, to).to_string(),
            from.to_string(),
            to.to_string(),
        ],
    )?;
    Ok(())
}

pub fn links_from(conn: &Connection, page: PageId) -> StoreResult<Vec<PageId>> {
    let mut stmt =
        conn.prepare("SELECT to_page FROM page_link WHERE from_page = ?1 ORDER BY to_page")?;
    let rows = stmt.query_map([page.to_string()], |row| row.get::<_, String>(0))?;
    rows.map(|row| Ok(PageId::from_uuid(uuid("page id", &row?)?)))
        .collect()
}

const CLAIM_COLUMNS: &str = "id, page_id, class, type, kind, status, evidence_status, fact_release,
     frame_independent, recheck, valid_from, valid_to, published_at, recorded_at, derived";

fn claim_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<Claim>> {
    let text = |index| row.get::<_, String>(index);
    let (id, page, class, ty, kind, status) =
        (text(0)?, text(1)?, text(2)?, text(3)?, text(4)?, text(5)?);
    let evidence: Option<String> = row.get(6)?;
    let release = text(7)?;
    let times: [Option<String>; 4] = [row.get(10)?, row.get(11)?, row.get(12)?, row.get(13)?];
    let flags: (bool, bool, bool) = (row.get(8)?, row.get(9)?, row.get(14)?);
    let build = move || -> StoreResult<Claim> {
        let [valid_from, valid_to, published_at, recorded_at] = times;
        Ok(Claim {
            id: ClaimId::from_uuid(uuid("claim id", &id)?),
            page_id: PageId::from_uuid(uuid("page id", &page)?),
            class: parse_enum("claim class", &class)?,
            ty: ClaimType::parse(&ty).ok_or_else(|| StoreError::Corrupt {
                field: "claim type",
                reason: ty.clone(),
            })?,
            kind: parse_enum("claim kind", &kind)?,
            status: parse_enum("claim status", &status)?,
            evidence_status: evidence
                .map(|e| parse_enum("evidence status", &e))
                .transpose()?,
            fact_release: parse_enum("fact release", &release)?,
            frame_independent: flags.0,
            recheck: flags.1,
            valid_from: optional_timestamp("valid_from", valid_from)?,
            valid_to: optional_timestamp("valid_to", valid_to)?,
            published_at: optional_timestamp("published_at", published_at)?,
            recorded_at: optional_timestamp("recorded_at", recorded_at)?,
            derived: flags.2,
        })
    };
    Ok(build())
}

/// The header of a claim; its content is in [`current_revision`].
pub fn claim(conn: &Connection, id: ClaimId) -> StoreResult<Claim> {
    conn.query_row(
        &format!("SELECT {CLAIM_COLUMNS} FROM claim WHERE id = ?1"),
        [id.to_string()],
        claim_from,
    )
    .optional()?
    .ok_or_else(|| not_found("claim", id))?
}

/// Writes a claim header. The rule of FR-058 and the rule that only a fact has an evidence status
/// are checked again here, because the schema cannot hold multi-column rules over columns that
/// change in place.
pub(crate) fn insert_claim(conn: &Connection, claim: &Claim) -> StoreResult<()> {
    claim
        .kind
        .check(claim.class, claim.ty, claim.fact_release)?;
    if claim.kind != ClaimKind::Fact && claim.evidence_status.is_some() {
        return Err(invalid(
            "evidence_status",
            "only a fact has an evidence status",
        ));
    }
    let time = |at: Option<brain_core::ports::Timestamp>| at.map(time::to_text);
    conn.execute(
        "INSERT INTO claim (id, origin_id, page_id, class, type, kind, status, evidence_status,
                            fact_release, frame_independent, recheck, valid_from, valid_to,
                            published_at, recorded_at, derived)
         VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            claim.id.to_string(),
            claim.page_id.to_string(),
            enum_text(&claim.class),
            claim.ty.as_str(),
            enum_text(&claim.kind),
            enum_text(&claim.status),
            claim.evidence_status.map(|e| enum_text(&e)),
            enum_text(&claim.fact_release),
            claim.frame_independent,
            claim.recheck,
            time(claim.valid_from),
            time(claim.valid_to),
            time(claim.published_at),
            time(claim.recorded_at),
            claim.derived,
        ],
    )?;
    Ok(())
}

fn update_claim(
    conn: &Connection,
    id: ClaimId,
    set: &str,
    args: &[&dyn rusqlite::ToSql],
) -> StoreResult<()> {
    let id_text = id.to_string();
    let mut all: Vec<&dyn rusqlite::ToSql> = vec![&id_text];
    all.extend_from_slice(args);
    let changed = conn.execute(
        &format!("UPDATE claim SET {set} WHERE id = ?1"),
        all.as_slice(),
    )?;
    if changed == 0 {
        return Err(not_found("claim", id));
    }
    Ok(())
}

pub fn set_claim_status(conn: &Connection, id: ClaimId, status: ClaimStatus) -> StoreResult<()> {
    update_claim(conn, id, "status = ?2", &[&enum_text(&status)])
}

/// Only a fact has an evidence status; `brain-core` decides, the store records.
pub fn set_evidence_status(
    conn: &Connection,
    id: ClaimId,
    status: EvidenceStatus,
) -> StoreResult<()> {
    let mut header = claim(conn, id)?;
    header.set_evidence_status(status)?;
    update_claim(conn, id, "evidence_status = ?2", &[&enum_text(&status)])
}

pub fn set_recheck(conn: &Connection, id: ClaimId, recheck: bool) -> StoreResult<()> {
    update_claim(conn, id, "recheck = ?2", &[&recheck])
}

/// The user released an existing claim as a fact (FR-058): kind, release and evidence status
/// follow from `brain-core`'s rule; the revisions stay as they are.
pub(crate) fn release_as_fact(conn: &Connection, id: ClaimId) -> StoreResult<()> {
    let header = claim(conn, id)?;
    let release = FactRelease::UserReleased;
    let kind = ClaimKind::determine(header.class, header.ty, release)?;
    let evidence = header
        .evidence_status
        .unwrap_or(EvidenceStatus::SingleSource);
    update_claim(
        conn,
        id,
        "kind = ?2, fact_release = ?3, evidence_status = ?4",
        &[
            &enum_text(&kind),
            &enum_text(&release),
            &enum_text(&evidence),
        ],
    )
}

/// The live claims of a wiki, reduced to what the duplicate check of intake compares. A claim is
/// live while it is neither proposed nor retired.
pub fn existing_claims(conn: &Connection, wiki_id: Uuid) -> StoreResult<Vec<ExistingClaim>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.frame_independent FROM claim c JOIN page p ON p.id = c.page_id
         WHERE p.wiki_id = ?1 AND c.status IN ('integrated', 'disagreeing') ORDER BY c.id",
    )?;
    let live = stmt
        .query_map([wiki_id.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut frames = conn.prepare("SELECT frame_id FROM claim_frame WHERE claim_id = ?1")?;
    live.into_iter()
        .map(|(id, frame_independent)| {
            let claim_id = ClaimId::from_uuid(uuid("claim id", &id)?);
            let key = revisions::current_key(conn, claim_id)?;
            let frame_ids = frames
                .query_map([&id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ExistingClaim {
                id: claim_id,
                key,
                frame_independent,
                frames: frame_ids
                    .iter()
                    .map(|frame| uuid("frame id", frame).map(PageId::from_uuid))
                    .collect::<StoreResult<_>>()?,
            })
        })
        .collect()
}

pub(crate) fn claim_class(conn: &Connection, id: ClaimId) -> StoreResult<(ClaimClass, ClaimType)> {
    let header = claim(conn, id)?;
    Ok((header.class, header.ty))
}
