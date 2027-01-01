//! What a user changes about a page apart from its text (FR-115, FR-116): its title and whether
//! it is in the trash. Both are rows beside the page, which itself never changes. Here are also
//! the SQL parts with which every other query of a page or a claim follows them.

use brain_core::ids::{new_id, PageId};
use brain_core::ports::Timestamp;
use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use super::browse::{page_from, StoredPage};
use crate::codec::{timestamp, uuid};
use crate::db::Query;
use crate::error::StoreResult;
use crate::time;

/// The ids of the pages in the trash.
pub(crate) const TRASHED: &str = super::trashed_sql!();

/// Whether the name `n` counts. A title belongs to the page that was created with it, else to the
/// one that got it last; two pages can have got the same one only on two devices.
macro_rules! name_counts_sql {
    () => {
        "(n.title_id = n.page_id OR NOT EXISTS (SELECT 1 FROM page o WHERE o.id = n.title_id)
           AND NOT EXISTS (
             SELECT 1 FROM page_name m WHERE m.title_id = n.title_id AND m.page_id <> n.page_id
               AND (length(m.named_at), m.named_at, m.id) > (length(n.named_at), n.named_at, n.id)))"
    };
}
pub(super) const NAME_COUNTS: &str = name_counts_sql!();

/// The columns [`page_from`] reads of the page `p`. Its title is the newest of its names, else the
/// one it was created with.
pub(super) const PAGE_COLUMNS: &str = concat!(
    "p.id, p.wiki_id, COALESCE((
         SELECT n.title FROM page_name n WHERE n.page_id = p.id AND ",
    name_counts_sql!(),
    " ORDER BY length(n.named_at) DESC, n.named_at DESC, n.id DESC LIMIT 1), p.title) AS current_title,
     p.kind, p.id IN ",
    super::trashed_sql!()
);

/// A page that is in the trash, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashedPage {
    pub page: StoredPage,
    pub at: Timestamp,
}

/// `at`, or the second after `before` when the clock went back behind it.
fn after(before: Option<&str>, what: &'static str, at: Timestamp) -> StoreResult<Timestamp> {
    Ok(match before {
        Some(before) => at.max(Timestamp::from_unix_seconds(
            timestamp(what, before)?.unix_seconds() + 1,
        )),
        None => at,
    })
}

/// Gives a page the title `title`, trimmed by the caller, which also checks that no other page has
/// or had it. The title it had stays as an earlier one. The newest name counts, so this one is
/// dated after the others also when the clock went back.
pub fn name_page(
    tx: &mut CrdtTransaction<'_>,
    page: PageId,
    title: &str,
    at: Timestamp,
) -> StoreResult<()> {
    let wiki = super::page(tx, page)?.wiki_id;
    let newest: Option<String> = tx.query_row(
        "SELECT named_at FROM page_name WHERE page_id = ?1
         ORDER BY length(named_at) DESC, named_at DESC LIMIT 1",
        &[&page.to_string()],
        |row| row.get(0),
    )?;
    let at = after(newest.as_deref(), "named_at", at)?;
    tx.execute(
        "INSERT INTO page_name (id, title_id, page_id, title, named_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            new_id().to_string(),
            PageId::derive(wiki, title).to_string(),
            page.to_string(),
            title,
            time::to_text(at),
        ],
    )?;
    Ok(())
}

/// Moves a page to the trash or takes it out. A page that is already there keeps its time. A move is
/// dated after the one before also when the clock went back: a value that stays the same is no write
/// for the synchronisation, and the state would end up with the time of another device's move.
pub fn set_trashed(
    tx: &mut CrdtTransaction<'_>,
    page: PageId,
    trashed: bool,
    at: Timestamp,
) -> StoreResult<()> {
    if super::page(tx, page)?.trashed == trashed {
        return Ok(());
    }
    let id = page.to_string();
    let before: Option<String> =
        tx.query_row("SELECT at FROM page_trash WHERE id = ?1", &[&id], |row| {
            row.get(0)
        })?;
    let at = after(before.as_deref(), "trash time", at)?;
    let values = params![id, trashed, time::to_text(at)];
    if before.is_some() {
        tx.execute(
            "UPDATE page_trash SET trashed = ?2, at = ?3 WHERE id = ?1",
            values,
        )?;
    } else {
        tx.execute(
            "INSERT INTO page_trash (id, trashed, at) VALUES (?1, ?2, ?3)",
            values,
        )?;
    }
    Ok(())
}

/// The pages in the trash, only those of `wiki` when one is given, the latest first.
pub fn trashed_pages(db: &mut impl Query, wiki: Option<Uuid>) -> StoreResult<Vec<TrashedPage>> {
    let rows = db.query_map(
        &format!(
            "SELECT {PAGE_COLUMNS}, t.at FROM page_trash t JOIN page p ON p.id = t.id
             WHERE t.trashed = 1 AND (?1 IS NULL OR p.wiki_id = ?1)
             ORDER BY length(t.at) DESC, t.at DESC, p.id"
        ),
        &[&wiki.map(|wiki| wiki.to_string())],
        |row| Ok((page_from(row)?, row.get::<_, String>(5)?)),
    )?;
    rows.into_iter()
        .map(|(page, at)| {
            Ok(TrashedPage {
                page: page?,
                at: timestamp("trash time", &at)?,
            })
        })
        .collect()
}

/// The page of a wiki that has or had this title, in the trash or not. This is how `[[Title]]`
/// links resolve.
pub fn find_page(db: &mut impl Query, wiki_id: Uuid, title: &str) -> StoreResult<Option<PageId>> {
    let created: Option<String> = db.query_row(
        "SELECT id FROM page WHERE wiki_id = ?1 AND title = ?2",
        params![wiki_id.to_string(), title],
        |row| row.get(0),
    )?;
    let found = match created {
        Some(id) => Some(id),
        None => db.query_row(
            &format!(
                "SELECT p.id FROM page_name n JOIN page p ON p.id = n.page_id
                 WHERE n.title_id = ?1 AND {NAME_COUNTS} LIMIT 1"
            ),
            &[&PageId::derive(wiki_id, title).to_string()],
            |row| row.get(0),
        )?,
    };
    found
        .map(|id| uuid("page id", &id).map(PageId::from_uuid))
        .transpose()
}
