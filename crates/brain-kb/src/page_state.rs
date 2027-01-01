//! The user's own actions on a page as a whole (Story 10, FR-115, FR-116): a new title, and the
//! way to the trash and back. Nothing is deleted, and no other page gets a new version.

use brain_core::actor::Actor;
use brain_core::ids::PageId;
use brain_store::db::{CrdtTransaction, Query, Transactions};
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

/// A page that was moved to the trash or out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedPage {
    pub page: StoredPage,
    /// The page was moved, but the upkeep that follows failed; the next one makes up for it.
    pub upkeep_failed: Option<String>,
}

/// Moves a page to the trash. Its claims rest there: they keep their state and are in no search,
/// answer or contradiction check.
pub fn trash_page(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
) -> KbResult<MovedPage> {
    require_user(actor, "move a page to the trash")?;
    move_page(db, env, page, true)
}

/// Takes a page out of the trash, with everything it had.
pub fn restore_page(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
) -> KbResult<MovedPage> {
    require_user(actor, "restore a page")?;
    move_page(db, env, page, false)
}

/// Upkeep follows: a claim elsewhere may now be undisputed, or contradicted by one that came back.
/// A failure of it, which can concern any claim, does not undo the user's action. For a page that
/// another device moved, the next upkeep here does the same.
fn move_page(
    db: &impl Transactions,
    env: &Env<'_>,
    page: PageId,
    trashed: bool,
) -> KbResult<MovedPage> {
    let page = db.write(|tx| -> KbResult<_> {
        wiki_repo::set_trashed(tx, page, trashed, env.clock.now())?;
        Ok(wiki_repo::page(tx, page)?)
    })?;
    let upkeep_failed = db
        .write(|tx| upkeep::run(tx, env))
        .err()
        .map(|error| error.to_string());
    Ok(MovedPage {
        page,
        upkeep_failed,
    })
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
