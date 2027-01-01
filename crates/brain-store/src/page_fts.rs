//! The prose index (Story 10, FR-105, R18): a device-local FTS5 index over the head texts of the
//! wiki pages, next to the claim index of [`crate::fts`].
//!
//! `page_fts_no_sync` is a rebuildable cache of the synchronised page versions. A virtual table
//! cannot carry a foreign key, so every write first checks `vault_device_uuid` against
//! `known_devices`. A page has one entry holding the text of each of its heads, so a conflict is
//! searchable by every side and a page is found once. Results come back in a fixed order (rank,
//! then page id), so identical inputs give identical output (FR-042).

use brain_core::ids::PageId;
use haex_crdt::CrdtTransaction;
use rusqlite::params;

use crate::codec::{require_device, uuid};
use crate::db::Query;
use crate::error::StoreResult;
use crate::fts::match_expression;
use crate::wiki_repo::{heads, TRASHED};

/// The text indexed for a page, or `None` for a page without prose: the text of each head,
/// newest first, one blank line apart.
fn index_text(db: &mut impl Query, page: PageId) -> StoreResult<Option<String>> {
    let texts: Vec<String> = heads(db, page)?
        .into_iter()
        .filter_map(|version| version.text)
        .collect();
    Ok((!texts.is_empty()).then(|| texts.join("\n\n")))
}

fn insert_entry(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    page: PageId,
    text: &str,
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO page_fts_no_sync (page_id, vault_device_uuid, text) VALUES (?1, ?2, ?3)",
        params![page.to_string(), device, text],
    )?;
    Ok(())
}

/// Rebuilds the index of `device` from the head texts and returns how many pages it holds.
/// Entries of other devices are not touched; repeating it gives the same index. Runs in the
/// caller's transaction, so the index is never seen half rebuilt.
pub fn rebuild(tx: &mut CrdtTransaction<'_>, device: &str) -> StoreResult<usize> {
    require_device(tx, device)?;
    tx.execute(
        "DELETE FROM page_fts_no_sync WHERE vault_device_uuid = ?1",
        &[&device],
    )?;
    let ids = tx.query_map(
        "SELECT DISTINCT page_id FROM page_version ORDER BY page_id",
        &[],
        |row| row.get::<_, String>(0),
    )?;
    let mut indexed = 0;
    for id in ids {
        let page = PageId::from_uuid(uuid("page id", &id)?);
        if let Some(text) = index_text(tx, page)? {
            insert_entry(tx, device, page, &text)?;
            indexed += 1;
        }
    }
    Ok(indexed)
}

/// Brings the entry of one page up to date: replaced while the page has prose, dropped
/// otherwise. Call it after a version was saved, and after versions arrived by synchronisation.
pub fn reindex_page(tx: &mut CrdtTransaction<'_>, device: &str, page: PageId) -> StoreResult<()> {
    require_device(tx, device)?;
    let text = index_text(tx, page)?;
    tx.execute(
        "DELETE FROM page_fts_no_sync WHERE page_id = ?1 AND vault_device_uuid = ?2",
        params![page.to_string(), device],
    )?;
    if let Some(text) = text {
        insert_entry(tx, device, page, &text)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageHit {
    pub page_id: PageId,
    /// FTS5 rank (bm25); lower is better.
    pub rank: f64,
}

/// Pages on `device` whose indexed prose contains every word of `query`, best first, ties by
/// page id. Text that has no word gives no hits. A page in the trash is none, while its entry stays.
pub fn search(
    db: &mut impl Query,
    device: &str,
    query: &str,
    limit: usize,
) -> StoreResult<Vec<PageHit>> {
    let Some(expression) = match_expression(query) else {
        return Ok(Vec::new());
    };
    let rows = db.query_map(
        &format!(
            "SELECT page_id, rank FROM page_fts_no_sync
             WHERE page_fts_no_sync MATCH ?1 AND vault_device_uuid = ?2
               AND page_id NOT IN {TRASHED}
             ORDER BY rank, page_id LIMIT ?3"
        ),
        params![expression, device, i64::try_from(limit).unwrap_or(i64::MAX)],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?)),
    )?;
    rows.into_iter()
        .map(|(id, rank)| {
            Ok(PageHit {
                page_id: PageId::from_uuid(uuid("page id", &id)?),
                rank,
            })
        })
        .collect()
}
