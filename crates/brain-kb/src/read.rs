//! Reading the knowledge base without a model (FR-088): `ask`, `search`, `where_from`,
//! `disagreements` and `viewpoints` of contracts/knowledge-access.md. Search results come in the
//! order of `brain-core::search_rank`, so the same wiki and the same question always give the same
//! answer (FR-042). A claim never comes without the ones that disagree with it.
//!
//! `ask` uses claims for a task: an expired claim is revalidated by fetching its sources again
//! when they are permitted and the caller may propose, otherwise it is delivered with a visible
//! warning (FR-049). `search` and the others only read and show an expired claim with its warning.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use brain_core::actor::Actor;
use brain_core::claim::{Atom, Claim, ClaimKind, Position};
use brain_core::conflict::{Disagreement, Reason};
use brain_core::freshness::Freshness;
use brain_core::ids::{ClaimId, PageId, QuoteId};
use brain_core::intake::Content;
use brain_core::recheck::RecheckDecision;
use brain_core::search_rank::{rank, Candidate};
use brain_store::db::Transactions;
use brain_store::disagreement_repo::{self, UserPosition};
use brain_store::wiki_repo::{self, QuoteRef, StoredPage};
use brain_store::{fts, StoreError};
use uuid::Uuid;

use crate::access::require_read;
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::page_search::words;
use crate::recheck::{revalidate_claim, Checked, Revalidation};
use crate::view::{claim_view, origin, ClaimView, QuoteView, Warning};

/// Most hits read from the full-text index per word or query.
const SEARCH_LIMIT: usize = 10_000;

#[derive(Debug, Clone)]
pub struct Answer {
    /// Relevant claims, best first.
    pub claims: Vec<ClaimView>,
    /// What the wiki could not answer.
    pub gaps: Vec<String>,
}

/// What `search` looks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Query {
    /// Every word must occur in the claim.
    Terms(String),
    /// Structured claims about the subject, the property when given, and every scope atom.
    Structured {
        subject: Atom,
        property: Option<Atom>,
        scope: Vec<Atom>,
    },
}

/// Claims relevant to a question: a claim is relevant by the number of the question's words it
/// holds. Expired claims are revalidated or warned about (FR-049). A position comes with every other
/// position on its page, the topic, as `viewpoints` shows them (FR-057).
pub fn ask(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    question: &str,
    expert: Option<&str>,
) -> KbResult<Answer> {
    require_read(actor, "ask")?;
    let (wiki, relevance) = db.read(|r| -> KbResult<_> {
        let wiki = expert_wiki(r, expert)?;
        Ok((wiki, relevant_claims(r, env, question)?))
    })?;
    let mut checked = Checked::default();
    let mut topics = BTreeSet::new();
    let claims = with_other_sides(relevance, |id| {
        // Read claim by claim: a revalidation of an earlier claim may have checked this one's
        // quotes too.
        let view = db.read(|r| claim_view(r, env, id))?;
        if wiki.is_some_and(|wiki| view.page.wiki_id != wiki) {
            return Ok(None);
        }
        // Revalidating fetches and records, which an agent that may only read never causes.
        let view = if !view.freshness.is_expired() {
            view
        } else if actor.may_propose() {
            use_expired(db, env, &mut checked, view)?
        } else {
            with_expiry_warning(view)
        };
        let positions = if is_position(&view.claim) && topics.insert(view.page.id) {
            db.read(|r| positions_on(r, view.page.id))?
        } else {
            Vec::new()
        };
        Ok(Some((view.for_actor(actor), positions)))
    })?;
    let gaps = if claims.is_empty() {
        vec![format!("the wiki holds no claim for: {}", question.trim())]
    } else {
        Vec::new()
    };
    Ok(Answer { claims, gaps })
}

/// Ranked claims for terms or a structured query, with the same fields as `ask`.
pub fn search(
    db: &mut impl brain_store::db::Query,
    env: &Env<'_>,
    actor: &Actor,
    query: &Query,
    expert: Option<&str>,
) -> KbResult<Vec<ClaimView>> {
    require_read(actor, "search")?;
    let wiki = expert_wiki(db, expert)?;
    let hits: Vec<(ClaimId, u32)> = match query {
        Query::Terms(terms) => {
            // The terms as written, then with controlled terms as their ids, as structured
            // claims are indexed; a claim found both ways keeps its first place.
            let mut ids: Vec<ClaimId> = Vec::new();
            for query in [terms.clone(), with_term_ids(env, terms)?] {
                for hit in fts::search(db, env.device, &query, SEARCH_LIMIT)? {
                    if !ids.contains(&hit.claim_id) {
                        ids.push(hit.claim_id);
                    }
                }
            }
            let count = ids.len();
            ids.into_iter()
                .enumerate()
                .map(|(index, id)| (id, relevance(count - index)))
                .collect()
        }
        Query::Structured {
            subject,
            property,
            scope,
        } => {
            let mut hits = Vec::new();
            for hit in fts::lookup_structured(db, subject, property.as_ref())? {
                if in_scope(db, hit.claim_id, scope)? {
                    hits.push((hit.claim_id, 1));
                }
            }
            hits
        }
    };
    with_other_sides(hits, |id| {
        let view = with_expiry_warning(claim_view(db, env, id)?);
        if wiki.is_some_and(|wiki| view.page.wiki_id != wiki) {
            return Ok(None);
        }
        Ok(Some((view.for_actor(actor), Vec::new())))
    })
}

/// Where a claim comes from (FR-011): its quotes with evidence and provenance, the re-check
/// state, credibility and, for a source with a full copy, where that copy is.
pub fn where_from(
    db: &mut impl brain_store::db::Query,
    env: &Env<'_>,
    actor: &Actor,
    claim: ClaimId,
) -> KbResult<ClaimView> {
    require_read(actor, "show where a claim comes from")?;
    Ok(with_expiry_warning(claim_view(db, env, claim)?).for_actor(actor))
}

/// An open disagreement with both claims in full (FR-016).
#[derive(Debug, Clone)]
pub struct DisagreementView {
    pub disagreement: Disagreement,
    /// In the order of `disagreement.claims`.
    pub claims: [ClaimView; 2],
}

/// The open disagreements, oldest first, only those of `expert` when one is given. An agent gets no
/// explanation of a model: it may repeat words of a quote the agent may not see (FR-076).
pub fn disagreements(
    db: &mut impl brain_store::db::Query,
    env: &Env<'_>,
    actor: &Actor,
    expert: Option<&str>,
) -> KbResult<Vec<DisagreementView>> {
    require_read(actor, "list disagreements")?;
    let wiki = expert_wiki(db, expert)?;
    disagreement_repo::open_disagreements(db, wiki)?
        .into_iter()
        .map(|mut disagreement| {
            if let (Actor::Agent { .. }, Reason::Suggested { explanation, .. }) =
                (actor, &mut disagreement.reason)
            {
                explanation.clear();
            }
            let [a, b] = disagreement.claims;
            Ok(DisagreementView {
                claims: [
                    where_from(db, env, actor, a)?,
                    where_from(db, env, actor, b)?,
                ],
                disagreement,
            })
        })
        .collect()
}

/// The positions on one topic, side by side (FR-055, FR-060).
#[derive(Debug, Clone)]
pub struct ViewpointOverview {
    /// The page the positions are on: their topic.
    pub page: StoredPage,
    /// By holder and date, which says nothing about which one is right.
    pub positions: Vec<ClaimView>,
    /// What the user holds about claims of the page.
    pub own_positions: Vec<UserPosition>,
}

/// Who holds which position on what is asked. A page with a position that holds a word of the
/// question is shown with all its positions, so that a differing one in other words is not left out.
/// The pages come in the order of how much of the question their positions hold; the positions
/// themselves are never ranked (FR-055).
pub fn viewpoints(
    db: &mut impl brain_store::db::Query,
    env: &Env<'_>,
    actor: &Actor,
    question: &str,
) -> KbResult<Vec<ViewpointOverview>> {
    require_read(actor, "show viewpoints")?;
    let mut pages: BTreeMap<PageId, u32> = BTreeMap::new();
    for (id, relevance) in relevant_claims(db, env, question)? {
        let claim = wiki_repo::claim(db, id)?;
        // The index of this device may still hold a claim that another device retired.
        if is_position(&claim) {
            let best = pages.entry(claim.page_id).or_default();
            *best = (*best).max(relevance);
        }
    }
    let mut pages: Vec<(PageId, u32)> = pages.into_iter().collect();
    pages.sort_by_key(|(id, relevance)| (Reverse(*relevance), *id));
    pages
        .into_iter()
        .map(|(id, _)| overview(db, env, actor, id))
        .collect()
}

fn overview(
    db: &mut impl brain_store::db::Query,
    env: &Env<'_>,
    actor: &Actor,
    page: PageId,
) -> KbResult<ViewpointOverview> {
    let mut positions = Vec::new();
    for id in positions_on(db, page)? {
        positions.push(where_from(db, env, actor, id)?);
    }
    positions.sort_by_cached_key(|view| {
        let held = held_by(view);
        (
            held.map(|position| position.holder.to_lowercase()),
            held.and_then(|position| position.given_on),
            view.claim.id,
        )
    });
    Ok(ViewpointOverview {
        page: wiki_repo::page(db, page)?,
        positions,
        own_positions: disagreement_repo::user_positions_on_page(db, page)?,
    })
}

fn is_position(claim: &Claim) -> bool {
    claim.is_live() && claim.kind == ClaimKind::Position
}

fn positions_on(db: &mut impl brain_store::db::Query, page: PageId) -> KbResult<Vec<ClaimId>> {
    let claims = wiki_repo::claims_of_page(db, page)?;
    Ok(claims
        .iter()
        .filter(|claim| is_position(claim))
        .map(|claim| claim.id)
        .collect())
}

/// Who holds a position: a structured one says so in its value.
pub fn held_by(view: &ClaimView) -> Option<&Position> {
    match &view.content {
        Some(Content::Structured(value)) => value.position.as_ref(),
        Some(Content::FreeText(_)) | None => view.position.as_ref(),
    }
}

/// One quote with its provenance and re-check state, as recorded.
pub fn quote_origin(
    db: &mut impl brain_store::db::Query,
    env: &Env<'_>,
    actor: &Actor,
    quote: QuoteId,
) -> KbResult<QuoteView> {
    require_read(actor, "show a quote")?;
    Ok(match wiki_repo::quote(db, quote)? {
        QuoteRef::Present(quote) => {
            QuoteView::Present(Box::new(origin(db, env, *quote)?.for_actor(actor)))
        }
        QuoteRef::Removed(marker) => QuoteView::Removed(marker),
    })
}

/// The claims that hold a word of the question, each with the number of its words they hold.
fn relevant_claims(
    db: &mut impl brain_store::db::Query,
    env: &Env<'_>,
    question: &str,
) -> KbResult<BTreeMap<ClaimId, u32>> {
    let mut relevance: BTreeMap<ClaimId, u32> = BTreeMap::new();
    for word in question_words(env, question)? {
        for hit in fts::search(db, env.device, &word, SEARCH_LIMIT)? {
            *relevance.entry(hit.claim_id).or_default() += 1;
        }
    }
    Ok(relevance)
}

/// The words of a question, and the id of every controlled term it names in any language: a
/// structured claim is indexed by its language-neutral term ids, not by the surface forms.
fn question_words(env: &Env<'_>, question: &str) -> KbResult<Vec<String>> {
    let mut words = words(question);
    for code in env.vocabulary.language_codes() {
        let language = env.vocabulary.language(code)?;
        let terms = language.terms.find_in(question, &language.sentences);
        words.extend(terms.into_iter().map(|term| term.id));
    }
    words.sort_unstable();
    words.dedup();
    Ok(words)
}

/// `terms` with each surface form of a controlled term, in any language and of any number of
/// words, replaced by the term's id. Where forms of two languages overlap, the first and then the
/// longer one counts.
fn with_term_ids(env: &Env<'_>, terms: &str) -> KbResult<String> {
    let mut found = Vec::new();
    for code in env.vocabulary.language_codes() {
        let language = env.vocabulary.language(code)?;
        found.extend(language.terms.find_in(terms, &language.sentences));
    }
    found.sort_by_key(|term| (term.start, Reverse(term.end)));
    let mut replaced = String::new();
    let mut end = 0;
    for term in found {
        if term.start >= end {
            replaced.push_str(&terms[end..term.start]);
            replaced.push_str(&term.id);
            end = term.end;
        }
    }
    replaced.push_str(&terms[end..]);
    Ok(replaced)
}

fn relevance(points: usize) -> u32 {
    u32::try_from(points).unwrap_or(u32::MAX)
}

fn with_expiry_warning(mut view: ClaimView) -> ClaimView {
    if let Freshness::Expired { since } = view.freshness {
        view.warnings.push(Warning::Expired { since });
    }
    view
}

/// An expired claim used for a task: revalidated when its sources may be fetched, and read
/// again afterwards; still expired, not permitted or not possible to revalidate, it carries the
/// warning. A source that cannot be checked costs its own claims their freshness and not the
/// question its answer; a failure of the store is still an error. `checked` holds what
/// the same question already checked.
fn use_expired(
    db: &impl Transactions,
    env: &Env<'_>,
    checked: &mut Checked,
    view: ClaimView,
) -> KbResult<ClaimView> {
    let read_again = || -> KbResult<_> {
        Ok(with_expiry_warning(
            db.read(|r| claim_view(r, env, view.claim.id))?,
        ))
    };
    match revalidate_claim(db, env, checked, view.claim.id) {
        Ok(Revalidation::NotPermitted { .. }) => Ok(with_expiry_warning(view)),
        Ok(Revalidation::Checked(decisions))
            if !decisions
                .iter()
                .any(|decision| matches!(decision, RecheckDecision::Unreachable { .. })) =>
        {
            read_again()
        }
        Ok(Revalidation::Checked(_))
        | Err(
            KbError::Sources(_)
            | KbError::ChangedWhileFetching { .. }
            | KbError::Store(StoreError::Removed { .. }),
        ) => {
            // One source may have been checked while another could not be. That makes the claim look
            // fresh although it was not revalidated.
            let mut again = read_again()?;
            if !again.freshness.is_expired() {
                again
                    .warnings
                    .extend(with_expiry_warning(view).warnings.pop());
            }
            Ok(again)
        }
        Err(error) => Err(error),
    }
}

/// The hits, each with its relevance, and every claim that open disagreements connect them to, in
/// result order (FR-016). `read` returns a claim with others that must be shown next to it, or
/// `None` for one that is not asked for.
fn with_other_sides(
    hits: impl IntoIterator<Item = (ClaimId, u32)>,
    mut read: impl FnMut(ClaimId) -> KbResult<Option<(ClaimView, Vec<ClaimId>)>>,
) -> KbResult<Vec<ClaimView>> {
    let mut to_read: VecDeque<(ClaimId, u32)> = hits.into_iter().collect();
    let mut found: BTreeMap<ClaimId, ClaimView> = BTreeMap::new();
    let mut candidates = Vec::new();
    let mut together = Vec::new();
    while let Some((id, relevance)) = to_read.pop_front() {
        if found.contains_key(&id) {
            continue;
        }
        let Some((view, mut beside)) = read(id)? else {
            continue;
        };
        candidates.push(Candidate {
            claim: id,
            relevance,
            credibility: view.credibility.level,
            expired: view.freshness.is_expired(),
        });
        beside.extend(view.disagreements.iter().map(|open| open.other));
        for other in beside {
            together.push([id, other]);
            // After all hits: a claim that is none itself has no relevance of its own.
            to_read.push_back((other, 0));
        }
        found.insert(id, view);
    }
    Ok(rank(&candidates, &together)
        .into_iter()
        .filter_map(|id| found.remove(&id))
        .collect())
}

fn expert_wiki(
    db: &mut impl brain_store::db::Query,
    expert: Option<&str>,
) -> KbResult<Option<Uuid>> {
    let Some(name) = expert.map(str::trim) else {
        return Ok(None);
    };
    match wiki_repo::find_expert(db, name)? {
        Some(expert) => Ok(Some(expert.wiki_id)),
        None => Err(StoreError::NotFound {
            what: "expert",
            id: name.to_owned(),
        }
        .into()),
    }
}

fn in_scope(
    db: &mut impl brain_store::db::Query,
    claim: ClaimId,
    scope: &[Atom],
) -> KbResult<bool> {
    if scope.is_empty() {
        return Ok(true);
    }
    Ok(
        match wiki_repo::current_revision(db, claim)?.map(|r| r.content) {
            Some(Content::Structured(value)) => scope.iter().all(|atom| value.scope.contains(atom)),
            _ => false,
        },
    )
}
