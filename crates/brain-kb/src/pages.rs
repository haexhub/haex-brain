//! Pages of a wiki: created by the user or the assistant, never by another agent, and read with
//! the claims they hold.

use brain_core::actor::Actor;
use brain_core::claim::Claim;
use brain_core::ids::{derive_expert_id, derive_wiki_id, PageId};
use brain_store::db::Raw;
use brain_store::wiki_repo::{self, NewExpert, NewPage, PageKind, StoredExpert, StoredPage};
use brain_store::StoreError;
use rusqlite::Connection;

use crate::access::{require_own, require_read};
use crate::error::{KbError, KbResult};

#[derive(Debug, Clone)]
pub struct PageView {
    pub page: StoredPage,
    /// Every claim of the page in every status, by id.
    pub claims: Vec<Claim>,
}

/// Adds a page to the wiki of `expert`. An expert that does not exist yet is created with its
/// one wiki (FR-001); a title that the wiki already has is refused. The ids of expert, wiki and
/// page derive from the trimmed name and title, so two devices that add the same page offline
/// create the same rows.
pub fn add_page(
    conn: &mut Connection,
    actor: &Actor,
    expert: &str,
    title: &str,
    kind: PageKind,
) -> KbResult<StoredPage> {
    require_own(actor, "add a page")?;
    let (expert, title) = (expert.trim(), title.trim());
    if expert.is_empty() || title.is_empty() {
        return Err(KbError::Invalid(
            "a page needs an expert and a title".into(),
        ));
    }
    let wiki_id = match wiki_repo::find_expert(&mut Raw(conn), expert)? {
        Some(found) => found.wiki_id,
        None => create_expert(conn, expert)?.wiki_id,
    };
    if wiki_repo::find_page(&mut Raw(conn), wiki_id, title)?.is_some() {
        return Err(KbError::Invalid(format!(
            "the wiki of {expert} already has a page {title:?}"
        )));
    }
    let id = PageId::derive(wiki_id, title);
    wiki_repo::add_page(
        conn,
        &NewPage {
            id,
            wiki_id,
            title,
            kind,
        },
    )?;
    Ok(wiki_repo::page(&mut Raw(conn), id)?)
}

fn create_expert(conn: &mut Connection, name: &str) -> KbResult<StoredExpert> {
    let expert_id = derive_expert_id(name);
    wiki_repo::create_expert_with_wiki(
        conn,
        &NewExpert {
            expert_id,
            wiki_id: derive_wiki_id(expert_id),
            name,
            domain_description: "",
        },
    )?;
    wiki_repo::find_expert(&mut Raw(conn), name)?.ok_or_else(|| {
        KbError::Store(StoreError::NotFound {
            what: "expert",
            id: name.to_owned(),
        })
    })
}

/// The page with this title in the wiki of `expert`, both trimmed as when the page was added.
pub fn find_page(
    conn: &Connection,
    actor: &Actor,
    expert: &str,
    title: &str,
) -> KbResult<StoredPage> {
    require_read(actor, "read a page")?;
    let (expert, title) = (expert.trim(), title.trim());
    let missing = |what: &'static str, id: &str| {
        KbError::Store(StoreError::NotFound {
            what,
            id: id.to_owned(),
        })
    };
    let expert =
        wiki_repo::find_expert(&mut Raw(conn), expert)?.ok_or_else(|| missing("expert", expert))?;
    let id = wiki_repo::find_page(&mut Raw(conn), expert.wiki_id, title)?
        .ok_or_else(|| missing("page", title))?;
    Ok(wiki_repo::page(&mut Raw(conn), id)?)
}

pub fn page_view(conn: &Connection, actor: &Actor, id: PageId) -> KbResult<PageView> {
    require_read(actor, "read a page")?;
    Ok(PageView {
        page: wiki_repo::page(&mut Raw(conn), id)?,
        claims: wiki_repo::claims_of_page(&mut Raw(conn), id)?,
    })
}
