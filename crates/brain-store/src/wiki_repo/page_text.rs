//! The prose of a page as immutable versions (Story 10, FR-101, FR-107, FR-109): each version
//! names its parents, so history is a DAG, and a fork is two versions that name the same parent.
//! Heads are computed (R18): a head is a version no other version names as a parent.

use std::collections::BTreeSet;

use brain_core::ids::{
    derive_page_version_claim_ref_id, derive_page_version_link_id, derive_page_version_parent_id,
    derive_page_version_property_id, derive_page_version_tag_id, PageId, PageVersionId,
};
use brain_core::page_text::{ParsedText, MAX_TEXT_BYTES};
use brain_core::ports::Timestamp;
use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use super::revisions::Author;
use crate::codec::{exists, timestamp, uuid};
use crate::db::Query;
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;

/// A version to append. `parsed` is what [`brain_core::page_text::parse`] read from `text`; the
/// caller parses once, so the derived rows below are those of exactly this text.
#[derive(Debug, Clone)]
pub struct NewPageVersion<'a> {
    pub id: PageVersionId,
    pub page_id: PageId,
    /// Empty only for the first version of a page; one for an edit; every head for a merge.
    pub parents: &'a [PageVersionId],
    pub text: &'a str,
    pub parsed: &'a ParsedText,
    pub author: Author,
    pub reason: &'a str,
    pub at: Timestamp,
}

/// A stored version. `text` is `None` once the version was removed permanently (FR-061); the
/// version and its parents stay as ancestry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPageVersion {
    pub id: PageVersionId,
    pub page_id: PageId,
    pub parents: Vec<PageVersionId>,
    pub text: Option<String>,
    pub size: usize,
    pub author: Author,
    pub reason: String,
    pub at: Timestamp,
}

/// Appends a version and every row derived from its text, in the caller's transaction: on an
/// error the host rolls back all of it, so a version never exists without its links, claim
/// references, tags and properties.
///
/// Refused, and nothing written: an id that was removed permanently, a text over 256 KiB, a page
/// that does not exist, a repeated parent, a parent that is no version of this page, no parent
/// for a page that has versions, and a parent for the first version.
pub fn append_page_version(
    tx: &mut CrdtTransaction<'_>,
    version: &NewPageVersion<'_>,
) -> StoreResult<()> {
    let id = version.id.to_string();
    if exists(tx, "SELECT 1 FROM removed_content WHERE id = ?1", &[&id])? {
        return Err(StoreError::Removed {
            what: "page version",
            id,
        });
    }
    if version.text.len() > MAX_TEXT_BYTES {
        return Err(invalid(
            "text",
            "a page version holds at most 256 KiB of text",
        ));
    }
    let wiki = super::page(tx, version.page_id)?.wiki_id;
    check_parents(tx, version)?;
    let (author_kind, author_ref) = version.author.columns();
    tx.execute(
        "INSERT INTO page_version (id, page_id, text, size, author_kind, author_ref, reason, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id,
            version.page_id.to_string(),
            version.text,
            version.text.len() as i64, // at most 256 KiB, checked above
            author_kind,
            author_ref,
            version.reason,
            time::to_text(version.at),
        ],
    )?;
    for parent in version.parents {
        tx.execute(
            "INSERT INTO page_version_parent (id, version_id, parent_version_id)
             VALUES (?1, ?2, ?3)",
            params![
                derive_page_version_parent_id(version.id, *parent).to_string(),
                id,
                parent.to_string(),
            ],
        )?;
    }
    insert_derived(tx, version, wiki)
}

fn check_parents(db: &mut impl Query, version: &NewPageVersion<'_>) -> StoreResult<()> {
    let page = version.page_id.to_string();
    if version.parents.is_empty() {
        return if exists(
            db,
            "SELECT 1 FROM page_version WHERE page_id = ?1",
            &[&page],
        )? {
            Err(invalid(
                "parents",
                "a page with versions needs a parent version",
            ))
        } else {
            Ok(())
        };
    }
    let mut seen = BTreeSet::new();
    for parent in version.parents {
        if !seen.insert(*parent) {
            return Err(invalid("parents", format!("{parent} is named twice")));
        }
        let owner: Option<String> = db.query_row(
            "SELECT page_id FROM page_version WHERE id = ?1",
            &[&parent.to_string()],
            |row| row.get(0),
        )?;
        match owner {
            None => return Err(not_found("parent version", parent)),
            Some(owner) if owner != page => {
                return Err(invalid(
                    "parents",
                    format!("{parent} is a version of another page"),
                ))
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// Writes the derived rows. Each row's id comes from its identifying columns, and a heading or
/// alias that is `None` or empty is stored as `''`; rows that are equal after that are one row.
fn insert_derived(
    tx: &mut CrdtTransaction<'_>,
    version: &NewPageVersion<'_>,
    wiki: Uuid,
) -> StoreResult<()> {
    let id = version.id;
    let mut links = BTreeSet::new();
    for link in &version.parsed.links {
        let to = PageId::derive(wiki, &link.target);
        let heading = link.heading.as_deref().unwrap_or("");
        let alias = link.alias.as_deref().unwrap_or("");
        if !links.insert((to, heading, alias, link.embed)) {
            continue;
        }
        tx.execute(
            "INSERT INTO page_version_link (id, version_id, to_page_id, heading, alias, embed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                derive_page_version_link_id(id, to, heading, alias, link.embed).to_string(),
                id.to_string(),
                to.to_string(),
                heading,
                alias,
                link.embed,
            ],
        )?;
    }
    for claim in &version.parsed.claim_refs {
        tx.execute(
            "INSERT INTO page_version_claim_ref (id, version_id, claim_id, embed)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (version_id, claim_id, embed) DO NOTHING",
            params![
                derive_page_version_claim_ref_id(id, claim.claim_id, claim.embed).to_string(),
                id.to_string(),
                claim.claim_id.to_string(),
                claim.embed,
            ],
        )?;
    }
    for tag in &version.parsed.tags {
        tx.execute(
            "INSERT INTO page_version_tag (id, version_id, tag) VALUES (?1, ?2, ?3)
             ON CONFLICT (version_id, tag) DO NOTHING",
            params![
                derive_page_version_tag_id(id, tag).to_string(),
                id.to_string(),
                tag,
            ],
        )?;
    }
    for property in &version.parsed.properties {
        tx.execute(
            "INSERT INTO page_version_property (id, version_id, key, value, position)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                derive_page_version_property_id(id, &property.key, property.position).to_string(),
                id.to_string(),
                property.key,
                property.value,
                property.position as i64, // a position in a list read from at most 256 KiB
            ],
        )?;
    }
    Ok(())
}

const VERSION_COLUMNS: &str = "id, page_id, text, size, author_kind, author_ref, reason, at";

type VersionRow = (
    String,
    String,
    Option<String>,
    i64,
    String,
    String,
    String,
    String,
);

fn version_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<VersionRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    ))
}

fn version_from(db: &mut impl Query, row: VersionRow) -> StoreResult<StoredPageVersion> {
    let (id, page, text, size, kind, reference, reason, at) = row;
    let parents = db
        .query_map(
            "SELECT parent_version_id FROM page_version_parent WHERE version_id = ?1
             ORDER BY parent_version_id",
            &[&id],
            |row| row.get::<_, String>(0),
        )?
        .iter()
        .map(|parent| Ok(PageVersionId::from_uuid(uuid("parent version id", parent)?)))
        .collect::<StoreResult<Vec<_>>>()?;
    Ok(StoredPageVersion {
        id: PageVersionId::from_uuid(uuid("page version id", &id)?),
        page_id: PageId::from_uuid(uuid("page id", &page)?),
        parents,
        text,
        size: usize::try_from(size).map_err(|_| StoreError::Corrupt {
            field: "size",
            reason: size.to_string(),
        })?,
        author: Author::from_columns(&kind, reference)?,
        reason,
        at: timestamp("version time", &at)?,
    })
}

/// A version that no permanent removal has emptied.
const NOT_REMOVED: &str = "NOT EXISTS (SELECT 1 FROM removed_content
     WHERE removed_content.id = page_version.id AND removed_content.kind = 'page_version')";

/// One version by id. A version removed permanently is still there, without its text.
pub fn page_version(db: &mut impl Query, id: PageVersionId) -> StoreResult<StoredPageVersion> {
    let row = db
        .query_row(
            &format!("SELECT {VERSION_COLUMNS} FROM page_version WHERE id = ?1"),
            &[&id.to_string()],
            version_row,
        )?
        .ok_or_else(|| not_found("page version", id))?;
    version_from(db, row)
}

/// Every version of a page that still has its text, oldest first (by time, then id).
pub fn page_versions(db: &mut impl Query, page: PageId) -> StoreResult<Vec<StoredPageVersion>> {
    let rows = db.query_map(
        &format!(
            "SELECT {VERSION_COLUMNS} FROM page_version WHERE page_id = ?1 AND {NOT_REMOVED}
             ORDER BY id"
        ),
        &[&page.to_string()],
        version_row,
    )?;
    let mut versions = rows
        .into_iter()
        .map(|row| version_from(db, row))
        .collect::<StoreResult<Vec<_>>>()?;
    versions.sort_by(|left, right| left.at.cmp(&right.at).then_with(|| left.id.cmp(&right.id)));
    Ok(versions)
}

/// The versions of a page that no other version names as a parent, newest first (by time, then
/// id). One is the current text; more than one is a conflict, and all are returned (FR-109).
pub fn heads(db: &mut impl Query, page: PageId) -> StoreResult<Vec<StoredPageVersion>> {
    let rows = db.query_map(
        &format!(
            "SELECT {VERSION_COLUMNS} FROM page_version
             WHERE page_id = ?1 AND {NOT_REMOVED}
               AND NOT EXISTS (SELECT 1 FROM page_version_parent
                               WHERE parent_version_id = page_version.id)
             ORDER BY id"
        ),
        &[&page.to_string()],
        version_row,
    )?;
    let mut versions = rows
        .into_iter()
        .map(|row| version_from(db, row))
        .collect::<StoreResult<Vec<_>>>()?;
    versions.sort_by(|left, right| right.at.cmp(&left.at).then_with(|| right.id.cmp(&left.id)));
    Ok(versions)
}

/// The newest head of a page, `None` for a page without prose. After a fork the newest of the
/// heads, not the merge: use [`heads`] to see whether there is a conflict.
pub fn current_text(db: &mut impl Query, page: PageId) -> StoreResult<Option<StoredPageVersion>> {
    Ok(heads(db, page)?.into_iter().next())
}
