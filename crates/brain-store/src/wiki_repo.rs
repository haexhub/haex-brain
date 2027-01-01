//! Experts, wikis, pages and claims over a connection (data-model.md, "Wiki structure").
//!
//! History is append-only: a claim's content lives in revisions that point at their parent, and
//! only the status columns of a claim change in place. Readers take `&mut impl Query`, so they run
//! on the read view and inside a write; writers take the host's `&mut CrdtTransaction` and open
//! none of their own, so everything one operation writes commits or rolls back with the host's
//! transaction (research R17).

/// SQL: the ids of the pages in the trash. A macro, so that constants can be built from it.
macro_rules! trashed_sql {
    () => {
        "(SELECT id FROM page_trash WHERE trashed = 1)"
    };
}
pub(crate) use trashed_sql;

mod browse;
mod draft;
mod intake;
mod page_graph;
mod page_state;
mod page_text;
mod proposals;
mod quote_checks;
mod quotes;
mod renderings;
mod revisions;

use brain_core::claim::{Claim, ClaimKind, ClaimStatus, ClaimType, EvidenceStatus, FactRelease};
use brain_core::conflict::ComparedClaim;
use brain_core::ids::{derive_page_link_id, ClaimId, PageId};
use brain_core::intake::{Content, ExistingClaim};
use haex_crdt::CrdtTransaction;
use rusqlite::{params, Row, ToSql};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::codec::{enum_text, exists, optional_timestamp, parse_enum, uuid};
use crate::db::Query;
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;

pub use browse::{
    claims_citing_quote, claims_of_page, experts, find_expert, frames_of_claim, inbound_links,
    page, pages_of_wiki, quote, StoredExpert, StoredPage,
};
pub use intake::{record_decision, FromModel, IntakeRecord, Recorded};
pub use page_graph::{
    backlinks, graph_edges, links_of_version, pages_by_property, pages_by_tag, properties_in_use,
    tags_in_use, unlinked_mentions, Backlink, ClaimEdge, PageEdge, PageGraph, PropertyInUse,
    StoredLink, TagInUse,
};
pub(crate) use page_state::TRASHED;
pub use page_state::{find_page, name_page, set_trashed, trashed_pages, TrashedPage};
pub use page_text::{
    append_page_version, current_text, heads, page_version, page_versions, NewPageVersion,
    StoredPageVersion,
};
pub(crate) use proposals::drafts_of_removed_revisions;
pub use proposals::{proposals, recorded_intake, MadeBy, RecordedIntake, StoredProposal};
pub use quote_checks::{add_quote_check, quote_checks, NewQuoteCheck, StoredQuoteCheck};
pub use quotes::{
    quotes_of_claim, quotes_of_source, QuoteEvidence, QuoteRef, StoredExcerpt, StoredQuote,
};
pub use renderings::{add_rendering, renderings, NewRendering, StoredRendering};
pub use revisions::{
    append_revision, current_revision, lookup_key, revisions, Author, NewRevision, StoredRevision,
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

/// Creates an expert together with its one wiki, in the caller's transaction (FR-001). Other
/// experts and their wikis are not touched.
pub fn create_expert_with_wiki(
    tx: &mut CrdtTransaction<'_>,
    expert: &NewExpert<'_>,
) -> StoreResult<()> {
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
    Ok(())
}

pub fn wiki_of_expert(db: &mut impl Query, expert_id: Uuid) -> StoreResult<Uuid> {
    let wiki: Option<String> = db.query_row(
        "SELECT id FROM wiki WHERE expert_id = ?1",
        &[&expert_id.to_string()],
        |row| row.get(0),
    )?;
    wiki.ok_or_else(|| not_found("wiki of expert", expert_id))
        .and_then(|id| uuid("wiki id", &id))
}

pub fn add_page(tx: &mut CrdtTransaction<'_>, page: &NewPage<'_>) -> StoreResult<()> {
    tx.execute(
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

/// Records a link between pages; recording it again changes nothing.
pub fn add_page_link(tx: &mut CrdtTransaction<'_>, from: PageId, to: PageId) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO page_link (id, from_page, to_page) VALUES (?1, ?2, ?3)
         ON CONFLICT (from_page, to_page) DO NOTHING",
        params![
            derive_page_link_id(from, to).to_string(),
            from.to_string(),
            to.to_string(),
        ],
    )?;
    Ok(())
}

pub fn links_from(db: &mut impl Query, page: PageId) -> StoreResult<Vec<PageId>> {
    db.query_map(
        "SELECT to_page FROM page_link WHERE from_page = ?1 ORDER BY to_page",
        &[&page.to_string()],
        |row| row.get::<_, String>(0),
    )?
    .iter()
    .map(|id| Ok(PageId::from_uuid(uuid("page id", id)?)))
    .collect()
}

const CLAIM_COLUMNS: &str = concat!(
    "id, page_id, class, type, kind, status, evidence_status, fact_release,
     frame_independent, recheck, valid_from, valid_to, published_at, recorded_at, derived,
     page_id IN ",
    trashed_sql!()
);

fn claim_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<Claim>> {
    let text = |index| row.get::<_, String>(index);
    let (id, page, class, ty, kind, status) =
        (text(0)?, text(1)?, text(2)?, text(3)?, text(4)?, text(5)?);
    let evidence: Option<String> = row.get(6)?;
    let release = text(7)?;
    let times: [Option<String>; 4] = [row.get(10)?, row.get(11)?, row.get(12)?, row.get(13)?];
    let flags: [bool; 4] = [row.get(8)?, row.get(9)?, row.get(14)?, row.get(15)?];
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
            frame_independent: flags[0],
            recheck: flags[1],
            valid_from: optional_timestamp("valid_from", valid_from)?,
            valid_to: optional_timestamp("valid_to", valid_to)?,
            published_at: optional_timestamp("published_at", published_at)?,
            recorded_at: optional_timestamp("recorded_at", recorded_at)?,
            derived: flags[2],
            resting: flags[3],
        })
    };
    Ok(build())
}

/// The header of a claim; its content is in [`current_revision`].
pub fn claim(db: &mut impl Query, id: ClaimId) -> StoreResult<Claim> {
    db.query_row(
        &format!("SELECT {CLAIM_COLUMNS} FROM claim WHERE id = ?1"),
        &[&id.to_string()],
        claim_from,
    )?
    .ok_or_else(|| not_found("claim", id))?
}

/// Writes a claim header. The rule of FR-058 and the rule that only a fact has an evidence status
/// are checked again here, because the schema cannot hold multi-column rules over columns that
/// change in place.
pub(crate) fn insert_claim(tx: &mut CrdtTransaction<'_>, claim: &Claim) -> StoreResult<()> {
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
    tx.execute(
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

/// Sets columns of a claim header. A row whose columns already hold these values is left alone:
/// haex-crdt stamps every updated row with a new HLC, even when no value changes, and upkeep marks
/// expired claims at every start (research R17). The guard compares with `IS DISTINCT FROM`, the
/// spelling of `IS NOT` that haex-crdt's statement parser accepts for a parameter.
fn update_claim(
    tx: &mut CrdtTransaction<'_>,
    id: ClaimId,
    columns: &[(&str, &dyn ToSql)],
) -> StoreResult<()> {
    let id_text = id.to_string();
    let mut all: Vec<&dyn ToSql> = vec![&id_text];
    all.extend(columns.iter().map(|(_, value)| *value));
    let numbered = || {
        columns
            .iter()
            .enumerate()
            .map(|(i, (column, _))| (i + 2, column))
    };
    let set: Vec<String> = numbered().map(|(n, c)| format!("{c} = ?{n}")).collect();
    let differs: Vec<String> = numbered()
        .map(|(n, c)| format!("{c} IS DISTINCT FROM ?{n}"))
        .collect();
    let changed = tx.execute(
        &format!(
            "UPDATE claim SET {} WHERE id = ?1 AND ({})",
            set.join(", "),
            differs.join(" OR ")
        ),
        all.as_slice(),
    )?;
    if changed == 0 && !exists(tx, "SELECT 1 FROM claim WHERE id = ?1", &[&id_text])? {
        return Err(not_found("claim", id));
    }
    Ok(())
}

pub fn set_claim_status(
    tx: &mut CrdtTransaction<'_>,
    id: ClaimId,
    status: ClaimStatus,
) -> StoreResult<()> {
    update_claim(tx, id, &[("status", &enum_text(&status))])
}

/// Only a fact has an evidence status; `brain-core` decides, the store records.
pub fn set_evidence_status(
    tx: &mut CrdtTransaction<'_>,
    id: ClaimId,
    status: EvidenceStatus,
) -> StoreResult<()> {
    let mut header = claim(tx, id)?;
    header.set_evidence_status(status)?;
    update_claim(tx, id, &[("evidence_status", &enum_text(&status))])
}

/// Writes the status and the evidence status `brain-core` worked out on the header; a claim that
/// already has them is left alone.
pub fn set_standing(tx: &mut CrdtTransaction<'_>, claim: &Claim) -> StoreResult<()> {
    update_claim(
        tx,
        claim.id,
        &[
            ("status", &enum_text(&claim.status)),
            (
                "evidence_status",
                &claim.evidence_status.map(|status| enum_text(&status)),
            ),
        ],
    )
}

pub fn set_recheck(tx: &mut CrdtTransaction<'_>, id: ClaimId, recheck: bool) -> StoreResult<()> {
    update_claim(tx, id, &[("recheck", &recheck)])
}

/// The user released an existing claim as a fact (FR-058): kind, release and evidence status
/// follow from `brain-core`'s rule; the revisions stay as they are.
pub(crate) fn release_as_fact(tx: &mut CrdtTransaction<'_>, id: ClaimId) -> StoreResult<()> {
    let header = claim(tx, id)?;
    let release = FactRelease::UserReleased;
    let kind = ClaimKind::determine(header.class, header.ty, release)?;
    let evidence = header
        .evidence_status
        .unwrap_or(EvidenceStatus::SingleSource);
    update_claim(
        tx,
        id,
        &[
            ("kind", &enum_text(&kind)),
            ("fact_release", &enum_text(&release)),
            ("evidence_status", &enum_text(&evidence)),
        ],
    )
}

/// The live claims of a wiki, reduced to what the duplicate check of intake compares. A claim is
/// live while it is neither proposed nor retired and its page is not in the trash.
pub fn existing_claims(db: &mut impl Query, wiki_id: Uuid) -> StoreResult<Vec<ExistingClaim>> {
    let live = db.query_map(
        &format!(
            "SELECT c.id, c.frame_independent FROM claim c JOIN page p ON p.id = c.page_id
             WHERE p.wiki_id = ?1 AND p.id NOT IN {TRASHED}
               AND c.status IN ('integrated', 'disagreeing') ORDER BY c.id"
        ),
        &[&wiki_id.to_string()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
    )?;
    live.into_iter()
        .map(|(id, frame_independent)| {
            let claim_id = ClaimId::from_uuid(uuid("claim id", &id)?);
            let key = revisions::current_key(db, claim_id)?;
            let frame_ids = db.query_map(
                "SELECT frame_id FROM claim_frame WHERE claim_id = ?1",
                &[&id],
                |row| row.get::<_, String>(0),
            )?;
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

/// The live claims of a wiki, reduced to what the contradiction check compares. Opinions and
/// assessments contradict nothing (FR-054). Free text has no value: code cannot compare it, so
/// only a model can suggest that it contradicts something.
pub fn compared_claims(db: &mut impl Query, wiki_id: Uuid) -> StoreResult<Vec<ComparedClaim>> {
    let claims = db.query_map(
        &format!(
            "SELECT {CLAIM_COLUMNS} FROM claim
             WHERE page_id IN (SELECT id FROM page WHERE wiki_id = ?1)
               AND page_id NOT IN {TRASHED}
               AND type NOT IN ('assessment', 'opinion')
               AND status IN ('integrated', 'disagreeing')
             ORDER BY id"
        ),
        &[&wiki_id.to_string()],
        claim_from,
    )?;
    claims
        .into_iter()
        .map(|claim| {
            let claim = claim?;
            let value = match current_revision(db, claim.id)?.map(|r| r.content) {
                Some(Content::Structured(value)) => Some(value),
                Some(Content::FreeText(_)) | None => None,
            };
            let frames = frames_of_claim(db, claim.id)?;
            Ok(ComparedClaim {
                id: claim.id,
                ty: claim.ty,
                kind: claim.kind,
                value,
                frames: frames.iter().map(|link| link.frame).collect(),
                valid_from: claim.valid_from,
                valid_to: claim.valid_to,
            })
        })
        .collect()
}
