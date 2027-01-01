//! What the derived rows of the page versions say about a wiki (Story 10, FR-105, FR-107, R18):
//! backlinks, unlinked mentions, the tags and properties in use and their pages, and the edges of the graph.
//!
//! Only the heads of a page count. One head is the current text; while a page is in conflict,
//! every head counts, so nothing is hidden, and after the merge only the merge version does. All of
//! it is queries over the derived rows; the one text scan is the search for unlinked mentions,
//! which starts from the prose index.

use std::collections::{BTreeMap, BTreeSet};

use brain_core::ids::{ClaimId, PageId, PageVersionId};
use uuid::Uuid;

use super::page_state::{NAME_COUNTS, TRASHED};
use super::{heads, page};
use crate::codec::uuid;
use crate::db::Query;
use crate::error::StoreResult;
use crate::page_fts;

/// A version that no other version names as a parent. `v` is the alias of `page_version`.
const HEAD: &str =
    "NOT EXISTS (SELECT 1 FROM page_version_parent c WHERE c.parent_version_id = v.id)";

fn page_id(text: &str) -> StoreResult<PageId> {
    Ok(PageId::from_uuid(uuid("page id", text)?))
}

/// A page that links to another, structurally (`page_link`), in the prose of one of its heads, or
/// both. An embed (`![[Page]]`) is a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backlink {
    pub page_id: PageId,
    pub structural: bool,
    pub prose: bool,
}

/// The pages that link to `page` by the title it has or had, by page id. A page does not link to
/// itself, and one in the trash links to none.
pub fn backlinks(db: &mut impl Query, page: PageId) -> StoreResult<Vec<Backlink>> {
    let target = page.to_string();
    let mut found: BTreeMap<Uuid, (bool, bool)> = BTreeMap::new();
    let structural = db.query_map(
        &format!(
            "SELECT from_page FROM page_link
             WHERE to_page = ?1 AND from_page <> ?1 AND from_page NOT IN {TRASHED}"
        ),
        &[&target],
        |row| row.get::<_, String>(0),
    )?;
    for from in structural {
        found.entry(uuid("page id", &from)?).or_default().0 = true;
    }
    let prose = db.query_map(
        &format!(
            "SELECT DISTINCT v.page_id FROM page_version_link l
             JOIN page_version v ON v.id = l.version_id
             WHERE (l.to_page_id = ?1 OR l.to_page_id IN (
                     SELECT n.title_id FROM page_name n WHERE n.page_id = ?1 AND {NAME_COUNTS}))
               AND v.page_id <> ?1 AND v.page_id NOT IN {TRASHED} AND {HEAD}"
        ),
        &[&target],
        |row| row.get::<_, String>(0),
    )?;
    for from in prose {
        found.entry(uuid("page id", &from)?).or_default().1 = true;
    }
    Ok(found
        .into_iter()
        .map(|(id, (structural, prose))| Backlink {
            page_id: PageId::from_uuid(id),
            structural,
            prose,
        })
        .collect())
}

/// A link as one version's text holds it. `None` for no heading or no alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLink {
    /// The id of the title as written; after a rename the page has another one (see [`super::find_page`]).
    pub to_page: PageId,
    pub heading: Option<String>,
    pub alias: Option<String>,
    pub embed: bool,
}

/// The links of one version, by target page, heading, alias and embed. A version removed
/// permanently has none.
pub fn links_of_version(
    db: &mut impl Query,
    version: PageVersionId,
) -> StoreResult<Vec<StoredLink>> {
    let rows = db.query_map(
        "SELECT to_page_id, heading, alias, embed FROM page_version_link
         WHERE version_id = ?1 ORDER BY to_page_id, heading, alias, embed",
        &[&version.to_string()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        },
    )?;
    let none_if_empty = |text: String| (!text.is_empty()).then_some(text);
    rows.into_iter()
        .map(|(to, heading, alias, embed)| {
            Ok(StoredLink {
                to_page: page_id(&to)?,
                heading: none_if_empty(heading),
                alias: none_if_empty(alias),
                embed,
            })
        })
        .collect()
}

/// Whether `text` holds `title` as whole words, ignoring case.
fn mentions(text: &str, title: &str) -> bool {
    let fold = |text: &str| {
        text.chars()
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let (text, title) = (fold(text), fold(title.trim()));
    !title.is_empty()
        && text.char_indices().any(|(start, _)| {
            if !text[start..].starts_with(&title) {
                return false;
            }
            let end = start + title.len();
            let before = text[..start].chars().next_back();
            let after = text[end..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}

/// Pages of the same wiki whose head text names the title of `page` as words but neither links
/// to it in that text nor has a structural link to it, in the order of the prose index (rank,
/// then page id), except titles with no indexable token, which scan pages by id. The candidates
/// come from the prose index of `device` when the title has an indexable token, so it must be
/// current.
pub fn unlinked_mentions(
    db: &mut impl Query,
    device: &str,
    target: PageId,
) -> StoreResult<Vec<PageId>> {
    let stored = page(db, target)?;
    let linked: BTreeSet<PageId> = backlinks(db, target)?
        .into_iter()
        .map(|link| link.page_id)
        .collect();
    let candidates = if stored.title.chars().any(char::is_alphanumeric) {
        page_fts::search(db, device, &stored.title, usize::MAX)?
            .into_iter()
            .map(|hit| hit.page_id)
            .collect()
    } else {
        let ids = db.query_map(
            &format!("SELECT id FROM page WHERE wiki_id = ?1 AND id NOT IN {TRASHED} ORDER BY id"),
            &[&stored.wiki_id.to_string()],
            |row| row.get::<_, String>(0),
        )?;
        ids.iter()
            .map(|id| page_id(id))
            .collect::<StoreResult<Vec<_>>>()?
    };
    let mut found = Vec::new();
    for candidate in candidates {
        if candidate == target || linked.contains(&candidate) {
            continue;
        }
        if page(db, candidate)?.wiki_id != stored.wiki_id {
            continue;
        }
        let named = heads(db, candidate)?
            .iter()
            .filter_map(|version| version.text.as_deref())
            .any(|text| mentions(text, &stored.title));
        if named {
            found.push(candidate);
        }
    }
    Ok(found)
}

/// Pages, by page id, with a head that carries the tag. Tags are stored in lower case; `wiki`
/// narrows the search to one wiki.
pub fn pages_by_tag(
    db: &mut impl Query,
    wiki: Option<Uuid>,
    tag: &str,
) -> StoreResult<Vec<PageId>> {
    let ids = db.query_map(
        &format!(
            "SELECT DISTINCT v.page_id FROM page_version_tag t
             JOIN page_version v ON v.id = t.version_id
             JOIN page p ON p.id = v.page_id
             WHERE t.tag = ?1 AND (?2 IS NULL OR p.wiki_id = ?2)
               AND p.id NOT IN {TRASHED} AND {HEAD}
             ORDER BY v.page_id"
        ),
        &[
            &tag.trim().trim_start_matches('#').to_lowercase(),
            &wiki.map(|wiki| wiki.to_string()),
        ],
        |row| row.get::<_, String>(0),
    )?;
    ids.iter().map(|id| page_id(id)).collect()
}

/// Pages, by page id, with a head that has a property `key` with the value `value` (one value of
/// a list counts). Key and value are compared as written.
pub fn pages_by_property(
    db: &mut impl Query,
    wiki: Option<Uuid>,
    key: &str,
    value: &str,
) -> StoreResult<Vec<PageId>> {
    let ids = db.query_map(
        &format!(
            "SELECT DISTINCT v.page_id FROM page_version_property q
             JOIN page_version v ON v.id = q.version_id
             JOIN page p ON p.id = v.page_id
             WHERE q.key = ?1 AND q.value = ?2 AND (?3 IS NULL OR p.wiki_id = ?3)
               AND p.id NOT IN {TRASHED} AND {HEAD}
             ORDER BY v.page_id"
        ),
        &[&key, &value, &wiki.map(|wiki| wiki.to_string())],
        |row| row.get::<_, String>(0),
    )?;
    ids.iter().map(|id| page_id(id)).collect()
}

/// A tag that a head of at least one page carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagInUse {
    /// In lower case, without its `#`.
    pub tag: String,
    /// How many pages [`pages_by_tag`] lists for it.
    pub pages: u32,
}

/// One value of a property that a head of at least one page has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyInUse {
    pub key: String,
    /// As written; empty for a key without a value.
    pub value: String,
    /// How many pages [`pages_by_property`] lists for it.
    pub pages: u32,
}

/// Every tag of the pages of `wiki` (every wiki for `None`) with its number of pages, by tag.
pub fn tags_in_use(db: &mut impl Query, wiki: Option<Uuid>) -> StoreResult<Vec<TagInUse>> {
    db.query_map(
        &format!(
            "SELECT t.tag, COUNT(DISTINCT v.page_id) FROM page_version_tag t
             JOIN page_version v ON v.id = t.version_id
             JOIN page p ON p.id = v.page_id
             WHERE (?1 IS NULL OR p.wiki_id = ?1)
               AND p.id NOT IN {TRASHED} AND {HEAD}
             GROUP BY t.tag ORDER BY t.tag"
        ),
        &[&wiki.map(|wiki| wiki.to_string())],
        |row| {
            Ok(TagInUse {
                tag: row.get(0)?,
                pages: row.get(1)?,
            })
        },
    )
}

/// Every property value of the pages of `wiki` (every wiki for `None`) with its number of pages,
/// by key, then value.
pub fn properties_in_use(
    db: &mut impl Query,
    wiki: Option<Uuid>,
) -> StoreResult<Vec<PropertyInUse>> {
    db.query_map(
        &format!(
            "SELECT q.key, q.value, COUNT(DISTINCT v.page_id) FROM page_version_property q
             JOIN page_version v ON v.id = q.version_id
             JOIN page p ON p.id = v.page_id
             WHERE (?1 IS NULL OR p.wiki_id = ?1)
               AND p.id NOT IN {TRASHED} AND {HEAD}
             GROUP BY q.key, q.value ORDER BY q.key, q.value"
        ),
        &[&wiki.map(|wiki| wiki.to_string())],
        |row| {
            Ok(PropertyInUse {
                key: row.get(0)?,
                value: row.get(1)?,
                pages: row.get(2)?,
            })
        },
    )
}

/// A link from one page to another page that exists. A page pair is one edge, however many links
/// and kinds of link join them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageEdge {
    pub from: PageId,
    pub to: PageId,
    pub structural: bool,
    pub prose: bool,
}

/// A reference from the text of a page to a claim, which may be missing or removed; reading
/// resolves it. A page that references and embeds the same claim has both edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimEdge {
    pub from: PageId,
    pub claim: ClaimId,
    pub embed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageGraph {
    /// By `from`, then `to`.
    pub page_edges: Vec<PageEdge>,
    /// By `from`, then claim id, references before embeds.
    pub claim_edges: Vec<ClaimEdge>,
}

/// The edges of the pages of `wiki` (every wiki for `None`): page to page, from both link
/// tables, and page to claim. Links to a page that does not exist yet are no edge until it
/// does, a page's link to itself is none, and a page in the trash and its claims have none.
pub fn graph_edges(db: &mut impl Query, wiki: Option<Uuid>) -> StoreResult<PageGraph> {
    let wiki = wiki.map(|wiki| wiki.to_string());
    let mut pairs: BTreeMap<(Uuid, Uuid), (bool, bool)> = BTreeMap::new();
    let structural = db.query_map(
        &format!(
            "SELECT l.from_page, l.to_page FROM page_link l JOIN page f ON f.id = l.from_page
             WHERE l.from_page <> l.to_page AND (?1 IS NULL OR f.wiki_id = ?1)
               AND l.from_page NOT IN {TRASHED} AND l.to_page NOT IN {TRASHED}"
        ),
        &[&wiki],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (from, to) in structural {
        pairs
            .entry((uuid("page id", &from)?, uuid("page id", &to)?))
            .or_default()
            .0 = true;
    }
    let prose = db.query_map(
        &format!(
            "SELECT DISTINCT v.page_id, t.id FROM page_version_link l
             JOIN page_version v ON v.id = l.version_id
             JOIN page f ON f.id = v.page_id
             JOIN page t ON t.id = COALESCE(
                 (SELECT n.page_id FROM page_name n
                  WHERE n.title_id = l.to_page_id AND {NAME_COUNTS} LIMIT 1),
                 l.to_page_id)
             WHERE v.page_id <> t.id AND (?1 IS NULL OR f.wiki_id = ?1)
               AND f.id NOT IN {TRASHED} AND t.id NOT IN {TRASHED} AND {HEAD}"
        ),
        &[&wiki],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (from, to) in prose {
        pairs
            .entry((uuid("page id", &from)?, uuid("page id", &to)?))
            .or_default()
            .1 = true;
    }
    let claims = db.query_map(
        &format!(
            "SELECT DISTINCT v.page_id, r.claim_id, r.embed FROM page_version_claim_ref r
             JOIN page_version v ON v.id = r.version_id
             JOIN page f ON f.id = v.page_id
             WHERE (?1 IS NULL OR f.wiki_id = ?1) AND f.id NOT IN {TRASHED} AND {HEAD}
               AND NOT EXISTS (
                 SELECT 1 FROM claim c WHERE c.id = r.claim_id AND c.page_id IN {TRASHED})
             ORDER BY v.page_id, r.claim_id, r.embed"
        ),
        &[&wiki],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
            ))
        },
    )?;
    Ok(PageGraph {
        page_edges: pairs
            .into_iter()
            .map(|((from, to), (structural, prose))| PageEdge {
                from: PageId::from_uuid(from),
                to: PageId::from_uuid(to),
                structural,
                prose,
            })
            .collect(),
        claim_edges: claims
            .into_iter()
            .map(|(from, claim, embed)| {
                Ok(ClaimEdge {
                    from: page_id(&from)?,
                    claim: ClaimId::from_uuid(uuid("claim id", &claim)?),
                    embed,
                })
            })
            .collect::<StoreResult<_>>()?,
    })
}

#[cfg(test)]
#[path = "page_graph_tests.rs"]
mod page_graph_tests;
