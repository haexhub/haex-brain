//! The user's own actions on a page as a whole (Story 10, FR-115, FR-116): a new title, and the
//! way to the trash and back. Nothing is deleted, and no other page gets a new version.

use brain_core::actor::Actor;
use brain_core::ids::PageId;
use brain_store::db::{CrdtTransaction, Query};
use brain_store::wiki_repo::{self, StoredPage, TrashedPage};

use crate::access::require_user;
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::upkeep;

/// Gives a page a new title, trimmed. The titles it had keep leading to it. Refused when another
/// page has the title or had it, and for a page in the trash. The title it has now changes
/// nothing.
pub fn rename_page(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
    title: &str,
) -> KbResult<StoredPage> {
    require_user(actor, "rename a page")?;
    let title = title.trim();
    if title.is_empty() {
        return Err(KbError::Invalid("a page needs a title".into()));
    }
    let stored = wiki_repo::page(tx, page)?;
    refuse_trashed(&stored)?;
    if stored.title == title {
        return Ok(stored);
    }
    if let Some(holder) = wiki_repo::find_page(tx, stored.wiki_id, title)? {
        if holder != page {
            return Err(taken(&wiki_repo::page(tx, holder)?, title));
        }
    }
    wiki_repo::name_page(tx, page, title, env.clock.now())?;
    Ok(wiki_repo::page(tx, page)?)
}

/// Moves a page to the trash. Its claims rest there: they keep their state and are in no search,
/// answer or contradiction check. Upkeep runs with it, since a claim elsewhere may now be undisputed.
pub fn trash_page(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
) -> KbResult<StoredPage> {
    require_user(actor, "move a page to the trash")?;
    wiki_repo::set_trashed(tx, page, true, env.clock.now())?;
    upkeep::run(tx, env)?;
    Ok(wiki_repo::page(tx, page)?)
}

/// Takes a page out of the trash, with everything it had. Upkeep runs with it: it finds what a claim
/// taken in meanwhile contradicts. For a page another device restored, the next upkeep does.
pub fn restore_page(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
) -> KbResult<StoredPage> {
    require_user(actor, "restore a page")?;
    wiki_repo::set_trashed(tx, page, false, env.clock.now())?;
    upkeep::run(tx, env)?;
    Ok(wiki_repo::page(tx, page)?)
}

/// The pages in the trash of every wiki, the latest first.
pub fn trashed_pages(db: &mut impl Query, actor: &Actor) -> KbResult<Vec<TrashedPage>> {
    require_user(actor, "list the trash")?;
    Ok(wiki_repo::trashed_pages(db, None)?)
}

/// Why `title` cannot be given to another page than `holder`.
pub(crate) fn taken(holder: &StoredPage, title: &str) -> KbError {
    let reason = match (holder.trashed, holder.title == title) {
        (true, _) => format!("the title {title:?} belongs to a page in the trash"),
        (false, true) => format!("the wiki already has a page {title:?}"),
        (false, false) => {
            format!(
                "the title {title:?} is an earlier one of the page {:?}",
                holder.title
            )
        }
    };
    KbError::Invalid(reason)
}

/// A page in the trash is not changed.
pub(crate) fn refuse_trashed(page: &StoredPage) -> KbResult<()> {
    if page.trashed {
        return Err(KbError::Invalid(format!(
            "the page {:?} is in the trash",
            page.title
        )));
    }
    Ok(())
}
