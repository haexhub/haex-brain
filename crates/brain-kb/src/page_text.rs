//! The prose of a wiki page (Story 10, FR-101 to FR-111): reading it with the claims it cites,
//! its history, and saving and merging versions. Prose is the owner's own text and no evidence;
//! a save never creates or changes a claim (FR-104), and no language model takes part (FR-111).
//!
//! The page language is German (research R18), so statements are cut with its sentence rules.
//! A statement is verified while it references a claim that is integrated or disagreeing, and an
//! own note otherwise; the mark is computed on every read, because a claim's status changes
//! later (FR-103).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use brain_core::actor::Actor;
use brain_core::ids::{ClaimId, PageId, PageVersionId};
use brain_core::lang::SentenceRules;
use brain_core::page_text::{parse, ParsedText, Property};
use brain_store::db::{Query, Transactions};
use brain_store::wiki_repo::{self, Author, NewPageVersion, StoredPage, StoredPageVersion};
use brain_store::{page_fts, StoreError};

use crate::access::{require_own, require_read, require_user};
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::page_state::refuse_trashed;
use crate::pages::{find_page, readable_page};
use crate::view::{claim_view, ClaimView};

/// The language of every wiki page's prose.
pub const WIKI_LANGUAGE: &str = "de";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// References at least one claim that is integrated or disagreeing and does not rest.
    Verified,
    /// References no such claim; the owner's own words.
    OwnNote,
}

/// A sentence of a paragraph or list item. `range` lies on the text of its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementView {
    pub range: Range<usize>,
    pub mark: Mark,
    pub claims: Vec<ClaimId>,
}

#[derive(Debug, Clone)]
pub enum ReferenceState {
    /// The claim rests with its page in the trash (FR-116); only the user gets its card.
    Resting,
    /// The claim in whatever state it is in: its status says retired or proposed, and its quotes
    /// say which sources were removed (FR-106).
    Present(Box<ClaimView>),
    /// No such claim, for example one that another device has not synchronised yet. Saving a
    /// text with such a reference is not blocked.
    Missing,
}

/// A `{{claim:id}}` or `![[claim:id]]` of a version; an embed is shown as the claim's card.
#[derive(Debug, Clone)]
pub struct ClaimReference {
    pub id: ClaimId,
    pub embed: bool,
    pub state: ReferenceState,
}

/// A `[[Page]]` or `![[Page]]`. `page` is `None` while no page has that title.
#[derive(Debug, Clone)]
pub struct LinkView {
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
    pub embed: bool,
    pub page: Option<StoredPage>,
}

/// One head of a page: its version with everything read from its text.
#[derive(Debug, Clone)]
pub struct PageVersionView {
    pub version: StoredPageVersion,
    pub statements: Vec<StatementView>,
    pub references: Vec<ClaimReference>,
    pub links: Vec<LinkView>,
    pub tags: Vec<String>,
    pub properties: Vec<Property>,
}

/// A page that links to the opened page.
#[derive(Debug, Clone)]
pub struct PageBacklink {
    pub page: StoredPage,
    /// Through a link of the structure, a `page_link` row.
    pub structural: bool,
    /// Through the prose of one of its heads.
    pub prose: bool,
}

/// A page as `open_page` returns it. Its text is the owner's own and is no evidence.
#[derive(Debug, Clone)]
pub struct PageText {
    pub page: StoredPage,
    /// Every head, newest first. Empty while the page has no text, one normally, several while
    /// the page is in conflict (FR-109).
    pub heads: Vec<PageVersionView>,
    pub conflict: bool,
    pub backlinks: Vec<PageBacklink>,
    /// Pages of the same wiki whose prose names this page's title without linking to it.
    pub unlinked_mentions: Vec<StoredPage>,
}

/// Opens a page by id, for the user also one in the trash: its head versions with statements marked, claim cards, links, tags and
/// properties, and who links to it (FR-102, FR-103, FR-105, FR-106).
pub fn open_page(
    db: &mut impl Query,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
) -> KbResult<PageText> {
    require_read(actor, "open a page")?;
    let stored = readable_page(db, actor, page)?;
    let rules = &env.vocabulary.language(WIKI_LANGUAGE)?.sentences;
    let mut states: BTreeMap<ClaimId, ReferenceState> = BTreeMap::new();
    let mut heads = Vec::new();
    for head in wiki_repo::heads(db, page)? {
        heads.push(version_view(
            db,
            env,
            actor,
            rules,
            &stored,
            head,
            &mut states,
        )?);
    }
    let mut backlinks = Vec::new();
    for link in wiki_repo::backlinks(db, page)? {
        backlinks.push(PageBacklink {
            page: wiki_repo::page(db, link.page_id)?,
            structural: link.structural,
            prose: link.prose,
        });
    }
    let mut unlinked_mentions = Vec::new();
    for id in wiki_repo::unlinked_mentions(db, env.device, page)? {
        unlinked_mentions.push(wiki_repo::page(db, id)?);
    }
    Ok(PageText {
        page: stored,
        conflict: heads.len() > 1,
        heads,
        backlinks,
        unlinked_mentions,
    })
}

/// Opens the page with this title in the wiki of `expert`.
pub fn open_page_by_title(
    db: &mut impl Query,
    env: &Env<'_>,
    actor: &Actor,
    expert: &str,
    title: &str,
) -> KbResult<PageText> {
    let page = find_page(db, actor, expert, title)?.id;
    open_page(db, env, actor, page)
}

/// Every version of a page, oldest first, with its text, author, time, reason and parents
/// (FR-101, FR-107). A version removed permanently stays in its place without its text, so every
/// parent a version names is in the list and shows as removed (FR-061).
pub fn page_history(
    db: &mut impl Query,
    actor: &Actor,
    page: PageId,
) -> KbResult<Vec<StoredPageVersion>> {
    require_read(actor, "read the history of a page")?;
    readable_page(db, actor, page)?;
    let mut versions = wiki_repo::page_versions(db, page)?;
    let mut known: BTreeSet<PageVersionId> = versions.iter().map(|version| version.id).collect();
    // A removed version is never a head, so each one is a parent of a later version.
    let mut removed: Vec<PageVersionId> = versions
        .iter()
        .flat_map(|version| version.parents.iter().copied())
        .collect();
    while let Some(id) = removed.pop() {
        if known.insert(id) {
            let version = wiki_repo::page_version(db, id)?;
            removed.extend(version.parents.iter().copied());
            versions.push(version);
        }
    }
    versions.sort_by(|left, right| left.at.cmp(&right.at).then_with(|| left.id.cmp(&right.id)));
    Ok(versions)
}

fn version_view(
    db: &mut impl Query,
    env: &Env<'_>,
    actor: &Actor,
    rules: &SentenceRules,
    page: &StoredPage,
    version: StoredPageVersion,
    states: &mut BTreeMap<ClaimId, ReferenceState>,
) -> KbResult<PageVersionView> {
    let parsed = parse(version.text.as_deref().unwrap_or_default(), rules)?;
    for reference in &parsed.claim_refs {
        if let Entry::Vacant(slot) = states.entry(reference.claim_id) {
            slot.insert(reference_state(db, env, actor, reference.claim_id)?);
        }
    }
    let statements = parsed
        .statements
        .iter()
        .map(|statement| StatementView {
            range: statement.range.clone(),
            mark: mark_of(&statement.claim_ids, states),
            claims: statement.claim_ids.clone(),
        })
        .collect();
    let references = parsed
        .claim_refs
        .iter()
        .map(|reference| ClaimReference {
            id: reference.claim_id,
            embed: reference.embed,
            state: states[&reference.claim_id].clone(),
        })
        .collect();
    let mut links = Vec::new();
    for link in &parsed.links {
        links.push(LinkView {
            page: match wiki_repo::find_page(db, page.wiki_id, &link.target)? {
                Some(id) => Some(wiki_repo::page(db, id)?)
                    .filter(|target| !target.trashed || actor.may_decide()),
                None => None,
            },
            target: link.target.clone(),
            heading: link.heading.clone(),
            alias: link.alias.clone(),
            embed: link.embed,
        });
    }
    let ParsedText {
        tags, properties, ..
    } = parsed;
    Ok(PageVersionView {
        version,
        statements,
        references,
        links,
        tags,
        properties,
    })
}

fn reference_state(
    db: &mut impl Query,
    env: &Env<'_>,
    actor: &Actor,
    claim: ClaimId,
) -> KbResult<ReferenceState> {
    match claim_view(db, env, claim) {
        Ok(view) if view.claim.resting && !actor.may_decide() => Ok(ReferenceState::Resting),
        Ok(view) => Ok(ReferenceState::Present(Box::new(view.for_actor(actor)))),
        Err(KbError::Store(StoreError::NotFound { .. })) => Ok(ReferenceState::Missing),
        Err(error) => Err(error),
    }
}

fn mark_of(claims: &[ClaimId], states: &BTreeMap<ClaimId, ReferenceState>) -> Mark {
    let verifies = |id: &ClaimId| {
        matches!(
            &states[id],
            ReferenceState::Present(view)
                if view.claim.is_live()
        )
    };
    if claims.iter().any(verifies) {
        Mark::Verified
    } else {
        Mark::OwnNote
    }
}

const SAVE: &str = "save the text of a page";
const MERGE: &str = "merge the versions of a page";

/// Saves `text` as a new version of a page, a child of `parent`; `None` only for the first
/// version. The text is read first, so a text with raw HTML, over 256 KiB or with a nested
/// property is refused as a whole and the previous version stays current (FR-108). A parent that
/// is not a head makes a fork, which is shown as a conflict and loses nothing (FR-109); this
/// operation names exactly one parent, so it cannot merge heads. For the user and the assistant,
/// never another agent. Claims are not touched (FR-104).
pub fn save_page_text(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
    text: &str,
    reason: &str,
    parent: Option<PageVersionId>,
) -> KbResult<StoredPageVersion> {
    require_own(actor, SAVE)?;
    let parents: Vec<PageVersionId> = parent.into_iter().collect();
    append(db, env, actor, page, text, reason, |_| Ok(parents))
}

/// Saves `text` as a version that names every head of a page in conflict as its parent, which
/// ends the conflict (FR-109). The user's own action. Refused unless `heads` is exactly the set
/// of the page's heads when the version is written.
pub fn merge_page_text(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
    text: &str,
    heads: &[PageVersionId],
) -> KbResult<StoredPageVersion> {
    require_user(actor, MERGE)?;
    append(db, env, actor, page, text, "merge", |tx| {
        let current: BTreeSet<PageVersionId> = wiki_repo::heads(tx, page)?
            .into_iter()
            .map(|version| version.id)
            .collect();
        if current.len() < 2 {
            return Err(KbError::Invalid("the page has no conflict to merge".into()));
        }
        let named: BTreeSet<PageVersionId> = heads.iter().copied().collect();
        if named != current || named.len() != heads.len() {
            return Err(KbError::Invalid(
                "a merge names every head of the page, once each".into(),
            ));
        }
        Ok(heads.to_vec())
    })
}

fn append(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
    text: &str,
    reason: &str,
    parents: impl FnOnce(&mut brain_store::db::CrdtTransaction<'_>) -> KbResult<Vec<PageVersionId>>,
) -> KbResult<StoredPageVersion> {
    let rules = &env.vocabulary.language(WIKI_LANGUAGE)?.sentences;
    let parsed = parse(text, rules)?;
    let id = PageVersionId::new_random();
    let at = env.clock.now();
    db.write(|tx| {
        refuse_trashed(&wiki_repo::page(tx, page)?)?;
        let parents = parents(tx)?;
        wiki_repo::append_page_version(
            tx,
            &NewPageVersion {
                id,
                page_id: page,
                parents: &parents,
                text,
                parsed: &parsed,
                author: Author::of(actor),
                reason,
                at,
            },
        )?;
        page_fts::reindex_page(tx, env.device, page)?;
        Ok(wiki_repo::page_version(tx, id)?)
    })
}
