//! Optional help of a language model at intake (FR-042, FR-088): it reads free text into structure,
//! suspects conflicts code cannot see, and words a claim in another language. It only proposes. What
//! it returns goes through `brain_kb::propose` or the same deterministic checks, and
//! `brain_kb::propose` does all of this without a model too.
//!
//! An answer can fill in the structure of the claim and nothing else: page, sources, quotes, frames,
//! holder and release stay as the caller gave them (FR-029). An answer in any other form is left
//! out and named in the outcome. A failed call is an error, and nothing is proposed then. The
//! sources are fetched before the first call, so that every output names them.

pub(crate) mod answers;
pub(crate) mod prompts;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use brain_core::actor::Actor;
use brain_core::claim::{ClaimKind, FactRelease};
use brain_core::ids::ClaimId;
use brain_core::intake::Content;
use brain_core::validate::check_rendering;
use brain_kb::access::require_own;
use brain_kb::propose::{
    propose_with, FetchedProposal, ModelOutput, ModelShare, ProposalInput, ProposalOutcome,
    SuspectedConflict,
};
use brain_kb::{Env, KbError};
use brain_store::db::{Query, Transactions};
use brain_store::history_removal::RemovalTarget;
use brain_store::model_repo::ModelRecord;
use brain_store::wiki_repo::{self, NewRendering, StoredRevision};
use brain_store::{source_repo, StoreError};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::RunResult;
use crate::ports::{ModelRequest, ModelSettings};
use crate::recording::RecordedModel;
use crate::untrusted::Framed;

/// The most claims a model is asked to compare the new one with.
const COMPARED_LIMIT: usize = 20;

/// What a word counts that only one claim has.
const WORD_WEIGHT: usize = 1_000_000;

pub struct IntakeRunner<'a, D> {
    pub db: &'a D,
    pub env: &'a Env<'a>,
    pub model: &'a dyn RecordedModel,
    pub settings: ModelSettings,
}

/// The claims a question numbers, each with the revision it shows.
type Numbered = Vec<(ClaimId, Uuid)>;

#[derive(Debug)]
pub struct IntakeOutcome {
    pub proposal: ProposalOutcome,
    /// The claim was proposed as the model structured it, not as the caller wrote it.
    pub structured: bool,
    /// The records of every model output given for the proposal, in order.
    pub records: Vec<Uuid>,
    /// What of them had no usable form, by purpose.
    pub unusable: Vec<&'static str>,
}

/// What became of a wording a model gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rendered {
    Stored(Uuid),
    /// It does not say what the claim says; nothing was stored.
    Refused(String),
}

impl<D: Transactions> IntakeRunner<'_, D> {
    /// Proposes `input` for `caller`. Free text is read into structure first, unless the user
    /// releases it as a fact in its own words. The claim is then the assistant's, with the identity
    /// of the model; an agent's stays the agent's, or a model could lift it past the checks that
    /// keep an agent from integrating (FR-090). A structure the checks refuse is a rejected
    /// proposal: the caller can still propose the text itself.
    pub fn propose(&self, caller: &Actor, input: ProposalInput) -> RunResult<IntakeOutcome> {
        let mut fetched = FetchedProposal::fetch(self.db, self.env, caller, input)?;
        let mut actor = caller.clone();
        let mut share = ModelShare::default();
        let mut structured = false;
        let mut unusable = Vec::new();
        let input = fetched.input();
        if let (Content::FreeText(text), FactRelease::None) = (&input.content, input.release) {
            let request = self.structure_request(text, input)?;
            let record = self.model.complete(&request)?;
            share.outputs.push(output(&request, &record));
            match answers::structure(&record.output) {
                Ok(Some(value)) => {
                    fetched.structure(value);
                    structured = true;
                    if !matches!(caller, Actor::Agent { .. }) {
                        actor = Actor::Assistant {
                            model_identity_id: record.identity.id(),
                        };
                    }
                }
                Ok(None) => {}
                Err(_) => unusable.push(prompts::STRUCTURE.purpose),
            }
        }
        let input = fetched.input();
        // An agent's claim is not integrated, so nothing could disagree with it; and an explanation
        // may repeat words the agent may not see (FR-076).
        if !matches!(caller, Actor::Agent { .. }) && !input.ty.is_position_type() {
            if let Some((request, claims)) = self.conflict_request(input)? {
                let record = self.model.complete(&request)?;
                share.outputs.push(output(&request, &record));
                match answers::conflicts(&record.output) {
                    Ok(found) => share
                        .conflicts
                        .extend(found.into_iter().filter_map(|found| {
                            let (with, revision) = *claims.get(found.number.checked_sub(1)?)?;
                            Some(SuspectedConflict {
                                with,
                                revision,
                                explanation: found.explanation,
                                record: record.id,
                            })
                        })),
                    Err(_) => unusable.push(prompts::CONFLICTS.purpose),
                }
            }
        }
        let proposal = propose_with(self.db, self.env, &actor, fetched, &share)?;
        Ok(IntakeOutcome {
            proposal,
            structured,
            records: share.outputs.iter().map(|output| output.record).collect(),
            unusable,
        })
    }

    /// Words the current revision of `claim` in `language` and stores that as a rendering, which is
    /// never evidence (FR-038).
    pub fn render(&self, caller: &Actor, claim: ClaimId, language: &str) -> RunResult<Rendered> {
        require_own(caller, "add a rendering")?;
        self.env
            .vocabulary
            .language(language)
            .map_err(KbError::from)?;
        let revision = self
            .db
            .read(|db| wiki_repo::current_revision(db, claim))?
            .ok_or_else(|| StoreError::NotFound {
                what: "revision of claim",
                id: claim.to_string(),
            })?;
        let origin = [RemovalTarget::ClaimRevision(revision.id)];
        let record = self.model.complete(&self.request(
            &prompts::RENDERING,
            vec![
                Framed::new(
                    "claim",
                    &content_json(&revision.content).to_string(),
                    origin,
                ),
                Framed::new("language", language, []),
            ],
        ))?;
        let text = record.output.trim();
        if text.is_empty() {
            return Ok(Rendered::Refused("the wording is empty".into()));
        }
        if let Content::Structured(value) = &revision.content {
            if let Err(failures) = check_rendering(self.env.vocabulary, value, text, language) {
                let failures: Vec<String> = failures.iter().map(ToString::to_string).collect();
                return Ok(Rendered::Refused(failures.join("; ")));
            }
        }
        let id = Uuid::new_v4();
        self.db.write(|tx| {
            wiki_repo::add_rendering(
                tx,
                &NewRendering {
                    id,
                    revision_id: revision.id,
                    text,
                    language,
                    model_record_id: Some(&record.id.to_string()),
                },
            )
        })?;
        Ok(Rendered::Stored(id))
    }

    fn request(&self, prompt: &prompts::Prompt, data: Vec<Framed>) -> ModelRequest {
        ModelRequest {
            purpose: prompt.purpose,
            instructions: prompt.instructions,
            data,
            settings: self.settings,
        }
    }

    fn structure_request(&self, text: &str, input: &ProposalInput) -> RunResult<ModelRequest> {
        let origins = self.db.read(|db| known_versions(db, input))?;
        let quotes: Vec<&str> = input
            .quotes
            .iter()
            .map(|quote| quote.text.as_str())
            .collect();
        let mut terms = Vec::new();
        for quote in &input.quotes {
            let language = self
                .env
                .vocabulary
                .language(&quote.language)
                .map_err(KbError::from)?;
            for text in [text, &quote.text] {
                for term in language.terms.find_in(text, &language.sentences) {
                    let term = json!({ "term": term.id, "written": &text[term.start..term.end] });
                    if !terms.contains(&term) {
                        terms.push(term);
                    }
                }
            }
        }
        Ok(self.request(
            &prompts::STRUCTURE,
            vec![
                Framed::new("statement", text, origins.iter().copied()),
                Framed::new("type", input.ty.as_str(), []),
                Framed::new(
                    "quotes",
                    &json!(quotes).to_string(),
                    origins.iter().copied(),
                ),
                Framed::new("terms", &Value::from(terms).to_string(), origins),
            ],
        ))
    }

    /// The question about conflicts and the claims it numbers with their revisions, or `None` when
    /// there is nothing code cannot compare itself: structured claims are compared by rule (FR-041).
    fn conflict_request(
        &self,
        input: &ProposalInput,
    ) -> RunResult<Option<(ModelRequest, Numbered)>> {
        let is_fact = matches!(input.content, Content::Structured(_))
            || input.release == FactRelease::UserReleased;
        let candidates = self.db.read(|db| -> RunResult<_> {
            let page = wiki_repo::page(db, input.page)?;
            let mut candidates: Vec<(ClaimId, StoredRevision)> = Vec::new();
            for claim in wiki_repo::compared_claims(db, page.wiki_id)? {
                let both_structured =
                    claim.value.is_some() && matches!(input.content, Content::Structured(_));
                if both_structured || !(is_fact || claim.kind == ClaimKind::Fact) {
                    continue;
                }
                let revision = wiki_repo::current_revision(db, claim.id)?;
                candidates.extend(revision.map(|revision| (claim.id, revision)));
            }
            Ok(candidates)
        })?;
        if candidates.is_empty() {
            return Ok(None);
        }
        let statement = content_json(&input.content).to_string();
        let mut asked = words(&statement);
        for quote in &input.quotes {
            asked.extend(words(&quote.text));
        }
        // Those that share the most telling words come first: a word counts less the more claims have
        // it. Then by id, so that the same wiki gives the same question.
        let compared: Vec<_> = candidates
            .into_iter()
            .map(|(id, revision)| {
                let content = content_json(&revision.content);
                let words = words(&content.to_string());
                (id, revision.id, content, words)
            })
            .collect();
        let mut having: BTreeMap<&str, usize> = BTreeMap::new();
        for word in compared.iter().flat_map(|(.., words)| words) {
            *having.entry(word).or_default() += 1;
        }
        let likeness = |words: &BTreeSet<String>| -> usize {
            let shared = words.intersection(&asked);
            shared.map(|word| WORD_WEIGHT / having[word.as_str()]).sum()
        };
        let mut ranked: Vec<_> = compared
            .iter()
            .map(|(id, revision, content, words)| {
                (Reverse(likeness(words)), *id, *revision, content)
            })
            .collect();
        ranked.sort_by_key(|(likeness, id, ..)| (*likeness, *id));
        ranked.truncate(COMPARED_LIMIT);
        let numbered: Vec<Value> = ranked
            .iter()
            .enumerate()
            .map(|(index, (.., content))| json!({ "number": index + 1, "claim": content }))
            .collect();
        let revisions: Vec<RemovalTarget> = ranked
            .iter()
            .map(|(_, _, revision, _)| RemovalTarget::ClaimRevision(*revision))
            .collect();
        let origins = self.db.read(|db| known_versions(db, input))?;
        let request = self.request(
            &prompts::CONFLICTS,
            vec![
                Framed::new("new_claim", &statement, origins),
                Framed::new("claims", &Value::from(numbered).to_string(), revisions),
            ],
        );
        Ok(Some((
            request,
            ranked
                .iter()
                .map(|(_, id, revision, _)| (*id, *revision))
                .collect(),
        )))
    }
}

fn output(request: &ModelRequest, record: &ModelRecord) -> ModelOutput {
    let made_from = request.data.iter().flat_map(Framed::made_from);
    ModelOutput {
        record: record.id,
        made_from: made_from.copied().collect(),
    }
}

/// The versions stored of the cited sources, the one just fetched included: the text may be from
/// any of them.
fn known_versions(
    db: &mut impl Query,
    input: &ProposalInput,
) -> RunResult<BTreeSet<RemovalTarget>> {
    let mut versions = BTreeSet::new();
    for quote in &input.quotes {
        for source in source_repo::source_ids_by_locator(db, &quote.source.locator)? {
            let stored = source_repo::versions_of(db, source)?;
            versions.extend(
                stored
                    .iter()
                    .map(|version| RemovalTarget::SourceVersion(version.id)),
            );
        }
    }
    Ok(versions)
}

fn content_json(content: &Content) -> Value {
    match content {
        Content::Structured(value) => json!(value),
        Content::FreeText(text) => json!(text),
    }
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}
