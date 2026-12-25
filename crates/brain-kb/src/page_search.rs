//! Finding pages and reading prose beside claims (Story 10, FR-105): `find_pages` of
//! contracts/knowledge-access.md, and `ask_with_prose` and `search_with_prose`, which call
//! [`read::ask`] and [`read::search`] unchanged and add the pages whose prose matched.
//!
//! Prose is the owner's own text. It comes back in its own list, after the claim hits, and never
//! as part of an answer: when no claim matched and only prose did, the gaps say so. Every order
//! is fixed, so the same wiki and the same input always give the same result (FR-042), and no
//! model takes part (FR-088).

use std::collections::BTreeMap;

use brain_core::actor::Actor;
use brain_core::ids::PageId;
use brain_store::db::{Query as DbQuery, Transactions};
use brain_store::page_fts;
use brain_store::wiki_repo::{self, StoredPage};
use brain_store::StoreError;
use uuid::Uuid;

use crate::access::require_read;
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::read::{self, Answer, Query};
use crate::view::ClaimView;

/// The gap line when a question or search matched the owner's prose and no claim.
pub const ONLY_PROSE_GAP: &str = "only the owner's own text matched";

/// Most hits read from the prose index per query.
const PROSE_LIMIT: usize = 10_000;

/// What `find_pages` looks for. Every filter given must hold; at least one is needed.
#[derive(Debug, Clone, Copy, Default)]
pub struct PageFilter<'a> {
    /// A tag, with or without its `#`, in any case.
    pub tag: Option<&'a str>,
    /// A property key and one of its values, as written in the text.
    pub property: Option<(&'a str, &'a str)>,
    /// Words that must all occur in the title, or all in the prose.
    pub terms: Option<&'a str>,
    /// The name of an expert; only pages of its wiki.
    pub expert: Option<&'a str>,
}

/// How `find_pages` found a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageMatch {
    /// No terms were given: the page holds the tag, the property or is of the expert.
    Filter,
    /// Its title holds every word of the terms.
    Title,
    /// Its prose holds the terms: the owner's own text, never evidence for a claim.
    OwnText,
}

/// A page `find_pages` found, with how it matched.
#[derive(Debug, Clone, PartialEq)]
pub struct FoundPage {
    pub page: StoredPage,
    pub matched: PageMatch,
}

/// The answer of `ask_with_prose` and `search_with_prose`: the claim hits as `read` gives them,
/// and the pages whose prose matched, apart from them.
#[derive(Debug, Clone)]
pub struct ProseAnswer {
    pub claims: Vec<ClaimView>,
    /// Pages whose own text matched. The owner's text, never evidence for a claim.
    pub prose: Vec<StoredPage>,
    pub gaps: Vec<String>,
}

/// Pages whose current text carries the tag and the property and whose title or prose holds the
/// terms, in the wiki of the expert when one is named. With terms, pages whose title holds every
/// word come first, by title, then the other pages of the prose index in its order; without
/// terms the pages come by title. Each page says how it matched, so a prose match is marked as
/// the owner's own text (FR-105).
pub fn find_pages(
    db: &mut impl DbQuery,
    env: &Env<'_>,
    actor: &Actor,
    filter: PageFilter<'_>,
) -> KbResult<Vec<FoundPage>> {
    require_read(actor, "find pages")?;
    if filter.tag.is_none()
        && filter.property.is_none()
        && filter.terms.is_none()
        && filter.expert.is_none()
    {
        return Err(KbError::Invalid(
            "finding pages needs a tag, a property, terms or an expert".into(),
        ));
    }
    let wiki = expert_wiki(db, filter.expert)?;
    let mut allowed: Option<Vec<PageId>> = None;
    if let Some(tag) = filter.tag {
        allowed = Some(narrowed(allowed, wiki_repo::pages_by_tag(db, wiki, tag)?));
    }
    if let Some((key, value)) = filter.property {
        allowed = Some(narrowed(
            allowed,
            wiki_repo::pages_by_property(db, wiki, key, value)?,
        ));
    }
    let mut pages = match filter.terms {
        Some(terms) => pages_of_terms(db, env, wiki, terms)?,
        None => {
            let mut pages: Vec<StoredPage> = match &allowed {
                Some(ids) => ids
                    .iter()
                    .map(|id| wiki_repo::page(db, *id))
                    .collect::<Result<_, _>>()?,
                None => pages_in_scope(db, wiki)?,
            };
            pages.sort_by(|a, b| (&a.title, a.id).cmp(&(&b.title, b.id)));
            found(pages, PageMatch::Filter)
        }
    };
    if let Some(ids) = &allowed {
        pages.retain(|found| ids.contains(&found.page.id));
    }
    Ok(pages)
}

fn found(pages: Vec<StoredPage>, matched: PageMatch) -> Vec<FoundPage> {
    pages
        .into_iter()
        .map(|page| FoundPage { page, matched })
        .collect()
}

/// [`read::ask`] with the pages whose prose holds words of the question. A page ranks by the
/// number of words it holds, then by the sum of their bm25 ranks (research R18), then by page id.
pub fn ask_with_prose(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    question: &str,
    expert: Option<&str>,
) -> KbResult<ProseAnswer> {
    let Answer { claims, mut gaps } = read::ask(db, env, actor, question, expert)?;
    let prose = db.read(|r| -> KbResult<_> {
        let wiki = expert_wiki(r, expert)?;
        let mut words_held: BTreeMap<PageId, (u32, f64)> = BTreeMap::new();
        for word in words(question) {
            for hit in page_fts::search(r, env.device, &word, PROSE_LIMIT)? {
                let (held, rank) = words_held.entry(hit.page_id).or_default();
                *held += 1;
                *rank += hit.rank;
            }
        }
        let mut ranked: Vec<(PageId, (u32, f64))> = words_held.into_iter().collect();
        ranked.sort_by(
            |(left, (left_held, left_rank)), (right, (right_held, right_rank))| {
                right_held
                    .cmp(left_held)
                    .then(left_rank.total_cmp(right_rank))
                    .then(left.cmp(right))
            },
        );
        pages_in_wiki(r, wiki, ranked.into_iter().map(|(id, _)| id))
    })?;
    note_only_prose(&claims, &prose, &mut gaps);
    Ok(ProseAnswer {
        claims,
        prose,
        gaps,
    })
}

/// [`read::search`] with the pages whose prose holds every word of a terms query, in the order
/// of the prose index. A structured query has no words and gives no prose.
pub fn search_with_prose(
    db: &mut impl DbQuery,
    env: &Env<'_>,
    actor: &Actor,
    query: &Query,
    expert: Option<&str>,
) -> KbResult<ProseAnswer> {
    let claims = read::search(db, env, actor, query, expert)?;
    let prose = match query {
        Query::Terms(terms) => {
            let wiki = expert_wiki(db, expert)?;
            prose_pages(db, env, wiki, terms)?
        }
        Query::Structured { .. } => Vec::new(),
    };
    let mut gaps = Vec::new();
    note_only_prose(&claims, &prose, &mut gaps);
    Ok(ProseAnswer {
        claims,
        prose,
        gaps,
    })
}

fn note_only_prose(claims: &[ClaimView], prose: &[StoredPage], gaps: &mut Vec<String>) {
    if claims.is_empty() && !prose.is_empty() {
        gaps.push(ONLY_PROSE_GAP.to_owned());
    }
}

/// `ids` narrowed to the pages already allowed, when there are any.
fn narrowed(allowed: Option<Vec<PageId>>, ids: Vec<PageId>) -> Vec<PageId> {
    match allowed {
        Some(allowed) => ids.into_iter().filter(|id| allowed.contains(id)).collect(),
        None => ids,
    }
}

/// The words of a text, each once, in lower case and without the punctuation around it, as the
/// prose index reads them: parts without a letter or digit are no words.
pub(crate) fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = text
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    words.sort_unstable();
    words.dedup();
    words
}

/// Pages whose title holds every word of `terms`, by title, then the pages whose prose holds
/// every word and that are not listed yet.
fn pages_of_terms(
    db: &mut impl DbQuery,
    env: &Env<'_>,
    wiki: Option<Uuid>,
    terms: &str,
) -> KbResult<Vec<FoundPage>> {
    let words = words(terms);
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let mut titled: Vec<StoredPage> = pages_in_scope(db, wiki)?
        .into_iter()
        .filter(|page| {
            let title = page.title.to_lowercase();
            words.iter().all(|word| title.contains(word.as_str()))
        })
        .collect();
    titled.sort_by(|a, b| (&a.title, a.id).cmp(&(&b.title, b.id)));
    let mut pages = found(titled, PageMatch::Title);
    for page in prose_pages(db, env, wiki, &words.join(" "))? {
        if pages.iter().all(|listed| listed.page.id != page.id) {
            pages.push(FoundPage {
                page,
                matched: PageMatch::OwnText,
            });
        }
    }
    Ok(pages)
}

/// Pages whose prose holds every word of `query`, in the order of the prose index.
fn prose_pages(
    db: &mut impl DbQuery,
    env: &Env<'_>,
    wiki: Option<Uuid>,
    query: &str,
) -> KbResult<Vec<StoredPage>> {
    let hits = page_fts::search(db, env.device, query, PROSE_LIMIT)?;
    pages_in_wiki(db, wiki, hits.into_iter().map(|hit| hit.page_id))
}

/// The pages of `ids`, in their order, that belong to `wiki` when one is given.
fn pages_in_wiki(
    db: &mut impl DbQuery,
    wiki: Option<Uuid>,
    ids: impl Iterator<Item = PageId>,
) -> KbResult<Vec<StoredPage>> {
    let mut pages = Vec::new();
    for id in ids {
        let page = wiki_repo::page(db, id)?;
        if wiki.is_none_or(|wiki| page.wiki_id == wiki) {
            pages.push(page);
        }
    }
    Ok(pages)
}

/// Every page of the wiki, or of every wiki.
fn pages_in_scope(db: &mut impl DbQuery, wiki: Option<Uuid>) -> KbResult<Vec<StoredPage>> {
    let wikis = match wiki {
        Some(wiki) => vec![wiki],
        None => wiki_repo::experts(db)?
            .into_iter()
            .map(|expert| expert.wiki_id)
            .collect(),
    };
    let mut pages = Vec::new();
    for wiki in wikis {
        pages.extend(wiki_repo::pages_of_wiki(db, wiki)?);
    }
    Ok(pages)
}

/// The wiki of the named expert, as `read` resolves it.
fn expert_wiki(db: &mut impl DbQuery, expert: Option<&str>) -> KbResult<Option<Uuid>> {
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
