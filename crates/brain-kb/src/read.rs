//! Reading the knowledge base without a model (FR-088): `ask`, `search` and `where_from` of
//! contracts/knowledge-access.md. Results come in the order of `brain-core::search_rank`, so the
//! same wiki and the same question always give the same answer (FR-042).
//!
//! `ask` uses claims for a task: an expired claim is revalidated by fetching its sources again
//! when they are permitted, otherwise it is delivered with a visible warning (FR-049). `search`
//! and `where_from` only read and show an expired claim with its warning.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use brain_core::actor::Actor;
use brain_core::claim::Atom;
use brain_core::freshness::Freshness;
use brain_core::ids::{ClaimId, QuoteId};
use brain_core::intake::Content;
use brain_core::recheck::RecheckDecision;
use brain_core::search_rank::{rank, Candidate};
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, QuoteRef};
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
/// holds. Expired claims are revalidated or warned about (FR-049).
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
        let mut relevance: BTreeMap<ClaimId, u32> = BTreeMap::new();
        for word in question_words(env, question)? {
            for hit in fts::search(r, env.device, &word, SEARCH_LIMIT)? {
                *relevance.entry(hit.claim_id).or_default() += 1;
            }
        }
        Ok((wiki, relevance))
    })?;
    let mut found = Vec::new();
    let mut checked = Checked::default();
    for (id, relevance) in relevance {
        // Read claim by claim: a revalidation of an earlier claim may have checked this one's
        // quotes too.
        let view = db.read(|r| claim_view(r, env, id))?;
        if wiki.is_some_and(|wiki| view.page.wiki_id != wiki) {
            continue;
        }
        let view = if view.freshness.is_expired() {
            use_expired(db, env, &mut checked, view)?
        } else {
            view
        };
        found.push((relevance, view.for_actor(actor)));
    }
    let claims = ordered(found);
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
    let hits: Vec<(u32, ClaimId)> = match query {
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
                .map(|(index, id)| (relevance(count - index), id))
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
                    hits.push((1, hit.claim_id));
                }
            }
            hits
        }
    };
    let mut found = Vec::new();
    for (relevance, id) in hits {
        let view = with_expiry_warning(claim_view(db, env, id)?);
        if wiki.is_none_or(|wiki| view.page.wiki_id == wiki) {
            found.push((relevance, view.for_actor(actor)));
        }
    }
    Ok(ordered(found))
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

fn ordered(found: Vec<(u32, ClaimView)>) -> Vec<ClaimView> {
    let candidates: Vec<Candidate> = found
        .iter()
        .map(|(relevance, view)| Candidate {
            claim: view.claim.id,
            relevance: *relevance,
            credibility: view.credibility.level,
            expired: view.freshness.is_expired(),
            disagreement: None,
        })
        .collect();
    let mut by_id: BTreeMap<ClaimId, ClaimView> = found
        .into_iter()
        .map(|(_, view)| (view.claim.id, view))
        .collect();
    rank(&candidates)
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect()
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
