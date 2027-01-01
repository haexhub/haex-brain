//! Proposing knowledge (contracts/knowledge-access.md, `propose`): from any actor, structured or
//! as free text, through the same model-free intake of `brain-core` (contract rules 2 and 3).
//!
//! Each cited source is fetched again, with permission asked first, so every quote is verified
//! against the full extracted text in memory (FR-037); that text is used for the evidence excerpt
//! (FR-094) and then dropped. The quotes already taken from a known source are checked against
//! that same fetch (FR-097). The proposal is attributed to its actor (FR-091). A proposal from
//! another agent is checked like any other and stays `checked`: only the user and the assistant
//! integrate (FR-090). The decision, with the extractions and verified quotes it rests on, is
//! recorded for offline replay (SC-014); upkeep runs after every intake (FR-048), in a write of
//! its own. The checks of the known sources' quotes, the intake and the decision are one write
//! after every fetch, so the decision rests on the claims as they are at that write (research R17).
//! A new claim that contradicts others is integrated all the same; the disagreements are recorded
//! with it (FR-014, FR-015).
//!
//! No model takes part here. What one contributed before comes as [`ModelShare`] and passes the same
//! checks (FR-042, FR-088).

use std::collections::BTreeSet;

use brain_core::actor::Actor;
use brain_core::claim::{ClaimType, FactRelease, Position, StructuredValue};
use brain_core::conflict::{Candidate, Finding};
use brain_core::ids::{ClaimId, PageId, QuoteId, SourceExtractionId};
use brain_core::intake::{
    intake, AcceptedQuote, Checks, Content, Context, Draft, FrameLink, QuoteDraft, SourceMaterial,
    SourceOrigin, Stage,
};
use brain_core::ports::PdfText;
use brain_core::quote::{evidence_excerpt, repository_excerpt};
use brain_store::db::{CrdtTransaction, Query, Transactions};
use brain_store::fts;
use brain_store::history_removal::RemovalTarget;
use brain_store::model_repo::add_model_record_inputs;
use brain_store::wiki_repo::{self, FromModel, IntakeRecord, QuoteEvidence, Recorded, StoredPage};
use uuid::Uuid;

use crate::access::require_propose;
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::page_state::refuse_trashed;
use crate::pages::readable_page;
use crate::recheck::recheck_against;
use crate::sources::{fetch_and_record, FetchedSource, SourceRequest};
use crate::standing::CONFIRMED_FRAMES;
use crate::upkeep;

#[derive(Debug, Clone, PartialEq)]
pub struct QuoteInput {
    pub source: SourceRequest,
    /// Exactly as in the source, in the source's language.
    pub text: String,
    pub language: String,
}

/// A claim draft as any caller offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct ProposalInput {
    pub page: PageId,
    pub ty: ClaimType,
    /// Structured, or free text that nobody structured (contract rule 3).
    pub content: Content,
    pub position: Option<Position>,
    pub quotes: Vec<QuoteInput>,
    pub frame_independent: bool,
    pub frames: Vec<FrameLink>,
    pub derived: bool,
    pub derived_from: Vec<ClaimId>,
    /// Honoured only for the user (FR-058).
    pub release: FactRelease,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProposalOutcome {
    pub proposal_id: Uuid,
    pub stage: Stage,
    pub recorded: Recorded,
    pub checks: Checks,
    /// Set exactly when the stage is `rejected`.
    pub rejection: Option<String>,
    /// Why a checked proposal was not integrated, when the actor may integrate.
    pub not_integrated: Option<String>,
    /// The quotes the checks accepted, in proposal order.
    pub quotes: Vec<QuoteId>,
    /// What the claim contradicts, or differs from only by frame, time or scope (FR-016, FR-018).
    pub findings: Vec<Finding>,
    /// Why the upkeep after the intake failed; what is recorded above stands, and the next upkeep
    /// makes up for it.
    pub upkeep_failed: Option<String>,
}

/// What recorded model outputs contributed to a proposal.
#[derive(Debug, Clone, Default)]
pub struct ModelShare {
    /// Every output given for the proposal.
    pub outputs: Vec<ModelOutput>,
    /// Conflicts a model suspects between the proposed claim and others.
    pub conflicts: Vec<SuspectedConflict>,
}

/// An output goes when the claim, a cited source or what it was made from is permanently removed
/// (FR-061).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOutput {
    pub record: Uuid,
    /// The content the question held. The record of a replayed output names the content of the
    /// earlier question, which had the same text.
    pub made_from: BTreeSet<RemovalTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuspectedConflict {
    pub with: ClaimId,
    /// The revision the model read. The suspicion is dropped when it is no longer the current one.
    pub revision: Uuid,
    pub explanation: String,
    /// The record of the output it is from.
    pub record: Uuid,
}

/// Runs a proposal through intake and records the decision.
pub fn propose(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    input: ProposalInput,
) -> KbResult<ProposalOutcome> {
    let fetched = FetchedProposal::fetch(db, env, actor, input)?;
    propose_with(db, env, actor, fetched, &ModelShare::default())
}

/// A proposal whose cited sources are fetched and recorded. A model is asked about it only now:
/// what it answers then names the sources, however the proposal ends (FR-061).
pub struct FetchedProposal {
    input: ProposalInput,
    /// The free text that [`Self::structure`] replaced, kept for a replay (SC-014).
    read_from: Option<String>,
    page: StoredPage,
    cited: Vec<Cited>,
}

impl FetchedProposal {
    pub fn fetch(
        db: &impl Transactions,
        env: &Env<'_>,
        actor: &Actor,
        input: ProposalInput,
    ) -> KbResult<Self> {
        require_propose(actor, "propose")?;
        let page = db.read(|r| -> KbResult<_> {
            refuse_trash(r, actor, &input)?;
            Ok(wiki_repo::page(r, input.page)?)
        })?;
        for quote in &input.quotes {
            env.vocabulary.language(&quote.language)?;
        }
        let cited = fetch_sources(db, env, &input.quotes)?;
        Ok(Self {
            input,
            read_from: None,
            page,
            cited,
        })
    }

    pub fn input(&self) -> &ProposalInput {
        &self.input
    }

    /// Puts the content into a structure and changes nothing else. A fact holds whoever states it,
    /// so only a position keeps its holder.
    pub fn structure(&mut self, mut value: StructuredValue) {
        let holder = self.input.position.take();
        value.position = holder.filter(|_| self.input.ty.is_position_type());
        let content = std::mem::replace(&mut self.input.content, Content::Structured(value));
        if let Content::FreeText(text) = content {
            self.read_from = Some(text);
        }
    }
}

/// [`propose`] with what models contributed. Refused when one of the outputs was permanently
/// removed meanwhile.
pub fn propose_with(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    fetched: FetchedProposal,
    share: &ModelShare,
) -> KbResult<ProposalOutcome> {
    require_propose(actor, "propose")?;
    let FetchedProposal {
        input,
        read_from,
        page,
        cited,
    } = fetched;
    let records: Vec<Uuid> = share.outputs.iter().map(|output| output.record).collect();
    let materials: Vec<SourceMaterial<'_>> = cited
        .iter()
        .map(|c| SourceMaterial {
            version: c.source.version.id,
            extraction: c.source.extraction.id,
            text: c.source.extraction.text.original(),
            language: &c.language,
            origin: SourceOrigin::External,
        })
        .collect();
    let draft = draft(actor, &input, &cited);
    let mut extractions: Vec<SourceExtractionId> = Vec::new();
    for c in &cited {
        if !extractions.contains(&c.source.extraction.id) {
            extractions.push(c.source.extraction.id);
        }
    }
    let now = env.clock.now();
    let proposal_id = Uuid::new_v4();
    // One write after the fetches: the earlier quotes of the known sources are checked, and the
    // duplicate check sees the claims as they are now; the decision and the index entry of its
    // claim commit with them.
    let (proposal, not_integrated, accepted, recorded) = db.write(|tx| -> KbResult<_> {
        // It can have been moved there during the fetches.
        refuse_trash(tx, actor, &input)?;
        for c in cited.iter().filter(|c| !c.source.new_source) {
            recheck_against(tx, env, &c.source)?;
        }
        let existing = wiki_repo::existing_claims(tx, page.wiki_id)?;
        let compared = wiki_repo::compared_claims(tx, page.wiki_id)?;
        let candidates = candidates(tx, draft.claim_id, &share.conflicts)?;
        let ctx = Context {
            vocabulary: env.vocabulary,
            sources: &materials,
            existing: &existing,
            compared: &compared,
            candidates: &candidates,
            confirmed_frames: &CONFIRMED_FRAMES,
            now,
            device: env.device,
        };
        let mut proposal = intake(&ctx, draft);
        let mut not_integrated = None;
        if proposal.stage() == Stage::Checked && !matches!(actor, Actor::Agent { .. }) {
            if let Err(error) = proposal.integrate(actor, now) {
                not_integrated = Some(error.to_string());
            }
        }
        let accepted: Vec<AcceptedQuote> = proposal
            .checked()
            .map(|checked| checked.quotes.clone())
            .unwrap_or_default();
        let evidence = accepted
            .iter()
            .map(|quote| quote_evidence(env, quote, &cited))
            .collect::<KbResult<Vec<_>>>()?;
        let recorded = wiki_repo::record_decision(
            tx,
            env.vocabulary.units(),
            &IntakeRecord {
                proposal_id,
                revision_id: Uuid::new_v4(),
                proposal: &proposal,
                evidence: &evidence,
                extractions: &extractions,
                model: FromModel {
                    read_from: read_from.as_deref(),
                    records: &records,
                },
                at: now,
            },
        )?;
        match &recorded {
            Recorded::NewClaim(claim) => fts::reindex_claim(tx, env.device, *claim)?,
            Recorded::AttachedSupport { to } => fts::reindex_claim(tx, env.device, *to)?,
            Recorded::Rejected | Recorded::Pending | Recorded::ReleasedExisting { .. } => {}
        }
        name_origins(tx, share, &recorded, &cited)?;
        Ok((proposal, not_integrated, accepted, recorded))
    })?;
    // The proposal is recorded: an error here would tell the caller to offer it again.
    let upkeep_failed = db
        .write(|tx| upkeep::run(tx, env))
        .err()
        .map(|error| error.to_string());
    Ok(ProposalOutcome {
        proposal_id,
        stage: proposal.stage(),
        recorded,
        checks: proposal.checks().clone(),
        rejection: proposal.rejection().map(|rejection| rejection.describe()),
        not_integrated,
        quotes: accepted.iter().map(|quote| quote.id).collect(),
        findings: proposal
            .checked()
            .map(|checked| checked.findings.clone())
            .unwrap_or_default(),
        upkeep_failed,
    })
}

/// A claim enters neither a page in the trash nor a frame there, where nobody would see it (FR-116).
fn refuse_trash(db: &mut impl Query, actor: &Actor, input: &ProposalInput) -> KbResult<()> {
    let frames = input.frames.iter().map(|link| link.frame);
    for id in std::iter::once(input.page).chain(frames) {
        refuse_trashed(&readable_page(db, actor, id)?)?;
    }
    Ok(())
}

/// The suspicions about claims that still say what the model read.
fn candidates(
    db: &mut impl Query,
    claim: ClaimId,
    conflicts: &[SuspectedConflict],
) -> KbResult<Vec<Candidate>> {
    let mut candidates = Vec::new();
    for conflict in conflicts {
        let current = wiki_repo::current_revision(db, conflict.with)?;
        if current.is_some_and(|current| current.id == conflict.revision) {
            candidates.push(Candidate {
                claims: [claim, conflict.with],
                explanation: conflict.explanation.clone(),
                record: conflict.record,
            });
        }
    }
    Ok(candidates)
}

/// Names the claim, the cited sources and what the question held as content of every output in
/// `share`: the claim was not stored yet when the model was called.
fn name_origins(
    tx: &mut CrdtTransaction<'_>,
    share: &ModelShare,
    recorded: &Recorded,
    cited: &[Cited],
) -> KbResult<()> {
    if share.outputs.is_empty() {
        return Ok(());
    }
    let mut contents: BTreeSet<RemovalTarget> = cited
        .iter()
        .map(|c| RemovalTarget::SourceVersion(c.source.version.id))
        .collect();
    let claim = match recorded {
        Recorded::NewClaim(id)
        | Recorded::AttachedSupport { to: id }
        | Recorded::ReleasedExisting { to: id } => Some(*id),
        Recorded::Rejected | Recorded::Pending => None,
    };
    if let Some(claim) = claim {
        let revision = wiki_repo::current_revision(tx, claim)?;
        contents.extend(revision.map(|revision| RemovalTarget::ClaimRevision(revision.id)));
    }
    for output in &share.outputs {
        add_model_record_inputs(tx, output.record, &(&contents | &output.made_from))?;
    }
    Ok(())
}

/// A source cited by the proposal, fetched once for all quotes that cite it.
struct Cited {
    request: SourceRequest,
    source: FetchedSource,
    /// The language of the first quote that cites it.
    language: String,
}

fn fetch_sources(
    db: &impl Transactions,
    env: &Env<'_>,
    quotes: &[QuoteInput],
) -> KbResult<Vec<Cited>> {
    let mut cited: Vec<Cited> = Vec::new();
    for quote in quotes {
        if cited.iter().any(|c| c.request.same_text(&quote.source)) {
            continue;
        }
        cited.push(Cited {
            request: quote.source.clone(),
            source: fetch_and_record(db, env, &quote.source, false)?,
            language: quote.language.clone(),
        });
    }
    Ok(cited)
}

fn draft(actor: &Actor, input: &ProposalInput, cited: &[Cited]) -> Draft {
    let quotes = input
        .quotes
        .iter()
        .map(|quote| {
            let source = cited
                .iter()
                .find(|c| c.request.same_text(&quote.source))
                .expect("every cited source was fetched");
            QuoteDraft {
                source_version: source.source.version.id,
                source_extraction: source.source.extraction.id,
                text: quote.text.clone(),
                language: quote.language.clone(),
            }
        })
        .collect();
    Draft {
        claim_id: ClaimId::new_random(),
        page_id: input.page,
        actor: actor.clone(),
        ty: input.ty,
        content: input.content.clone(),
        position: input.position.clone(),
        quotes,
        frame_independent: input.frame_independent,
        frames: input.frames.clone(),
        derived: input.derived,
        derived_from: input.derived_from.clone(),
        release: input.release,
    }
}

/// The extraction, evidence excerpt and page of an accepted quote, from the text in memory.
fn quote_evidence(
    env: &Env<'_>,
    quote: &AcceptedQuote,
    cited: &[Cited],
) -> KbResult<QuoteEvidence> {
    let cited = cited
        .iter()
        .find(|c| c.source.extraction.id == quote.source_extraction)
        .ok_or_else(|| KbError::Invalid("an accepted quote names no fetched source".into()))?;
    let extraction = &cited.source.extraction;
    let span = quote.verified.normalized_span();
    let excerpt = match &extraction.path {
        Some(_) => repository_excerpt(&extraction.text, span)?,
        None => {
            let rules = &env.vocabulary.language(&quote.language)?.sentences;
            evidence_excerpt(&extraction.text, span, rules)?
        }
    };
    // Only a PDF reports page starts, so only its text is copied to ask `PdfText` for the page.
    let page = extraction.page_starts.as_ref().and_then(|starts| {
        PdfText {
            text: extraction.text.original().to_owned(),
            extractor_version: extraction.fingerprint.extractor_version().to_owned(),
            page_starts: Some(starts.clone()),
        }
        .page_of(quote.verified.archived_span().start)
    });
    Ok(QuoteEvidence {
        quote: quote.id,
        extraction: extraction.id,
        excerpt,
        page,
    })
}
