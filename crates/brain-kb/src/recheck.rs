//! Revalidation of a claim by fetching its sources again (FR-049, FR-097, FR-098): permission
//! first, fetch through `brain-sources`, look for the quote in the text in memory, let
//! `brain-core::recheck` decide, and record the check, a new version or extraction, and the
//! `recheck` mark of the claims citing the quote. Excerpts are never touched.
//!
//! When the source cannot be fetched, a full copy of the quote's version stands in for it only
//! if this device can read its bytes and they have the version's hash; a synchronised full-copy
//! row without such bytes leaves the source unreachable (FR-098).

use std::collections::{BTreeMap, BTreeSet};

use brain_core::actor::Actor;
use brain_core::claim::Claim;
use brain_core::error::PortError;
use brain_core::freshness::Basis;
use brain_core::ids::{
    new_id, ArchiveHash, BlobId, ClaimId, QuoteId, RepositoryPath, SourceVersionId,
};
use brain_core::quote::{
    extraction_fingerprint, verify_quote, ExtractedText, QuoteSubmission, VerificationContext,
    VERIFIER_VERSION,
};
use brain_core::recheck::{decide, recheck_state, LocalFullCopy, Observation, RecheckDecision};
use brain_sources::archive::{Archived, SourceFetch, SourceRef, SourcesError};
use brain_sources::pdf_port;
use brain_store::db::{CrdtTransaction, Query, Transactions};
use brain_store::source_repo::{self, SourceType, StoredSource, StoredSourceVersion};
use brain_store::wiki_repo::{self, NewQuoteCheck, QuoteRef, StoredQuote};
use brain_store::StoreError;

use crate::access::require_propose;
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::sources::{fetch, record_version, FetchedSource, RepositoryFile};
use crate::view::{quote_record, recorded_checks};

/// What a revalidation did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revalidation {
    /// Every present quote was checked again; the decisions in quote order.
    Checked(Vec<RecheckDecision>),
    /// A source of the claim may not be fetched (FR-028); nothing was fetched.
    NotPermitted { locator: String },
}

/// What one operation already fetched. A fetch checks every quote of its document, so neither a
/// quote decided there nor a document that could not be fetched is fetched for again.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    decisions: BTreeMap<QuoteId, RecheckDecision>,
    /// Why a document, a version and its file in a repository, gave nothing to check against.
    failed: BTreeMap<(SourceVersionId, Option<RepositoryPath>), String>,
}

impl Checked {
    fn quote(
        &mut self,
        db: &impl Transactions,
        env: &Env<'_>,
        quote: &StoredQuote,
        source: &StoredSource,
        version: &StoredSourceVersion,
    ) -> KbResult<()> {
        if self.decisions.contains_key(&quote.id) {
            return Ok(());
        }
        let path = quote.location.as_ref().map(|(path, _)| path.clone());
        let document = (version.id, path);
        if let Some(detail) = self.failed.get(&document) {
            return Err(SourcesError::from(PortError::Failed {
                port: "FetchPort",
                detail: detail.clone(),
            })
            .into());
        }
        match refetch(db, env, quote, source, version) {
            Ok(decisions) => self.decisions.extend(decisions),
            Err(error) => {
                if let KbError::Sources(error) = &error {
                    self.failed.insert(document, error.to_string());
                }
                return Err(error);
            }
        }
        Ok(())
    }
}

/// Checks one quote against its source fetched again (FR-097). A quote that was permanently
/// removed cannot be checked. It fetches and records, so an agent needs `read_propose`.
pub fn recheck_quote(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    quote: QuoteId,
) -> KbResult<Revalidation> {
    require_propose(actor, "re-check a quote")?;
    let (quote, source, version) = db.read(|r| -> KbResult<_> {
        let quote = match wiki_repo::quote(r, quote)? {
            QuoteRef::Present(quote) => *quote,
            QuoteRef::Removed(marker) => {
                return Err(StoreError::Removed {
                    what: "quote",
                    id: marker.id,
                }
                .into())
            }
        };
        let (source, version) = source_of(r, &quote)?;
        Ok((quote, source, version))
    })?;
    if !permitted(env, &source)? {
        return Ok(Revalidation::NotPermitted {
            locator: source.locator,
        });
    }
    let decision = refetch(db, env, &quote, &source, &version)?
        .remove(&quote.id)
        .ok_or_else(|| StoreError::Removed {
            what: "quote",
            id: quote.id.to_string(),
        })?;
    Ok(Revalidation::Checked(vec![decision]))
}

/// Checks every present quote of a claim against its source fetched again. Permission is asked
/// for all sources before the first fetch, so a claim with one forbidden source fetches nothing.
///
/// `checked` holds what one operation checked: a question that finds many expired claims of one
/// source fetches the source once.
pub(crate) fn revalidate_claim(
    db: &impl Transactions,
    env: &Env<'_>,
    checked: &mut Checked,
    claim: ClaimId,
) -> KbResult<Revalidation> {
    let present = db.read(|r| -> KbResult<_> {
        let mut present = Vec::new();
        for quote in wiki_repo::quotes_of_claim(r, claim)? {
            if let QuoteRef::Present(quote) = quote {
                let (source, version) = source_of(r, &quote)?;
                present.push((*quote, source, version));
            }
        }
        Ok(present)
    })?;
    let mut quotes = Vec::new();
    for (quote, source, version) in present {
        if !permitted(env, &source)? {
            return Ok(Revalidation::NotPermitted {
                locator: source.locator,
            });
        }
        quotes.push((quote, source, version));
    }
    let mut decisions = Vec::new();
    for (quote, source, version) in &quotes {
        checked.quote(db, env, quote, source, version)?;
        // A quote removed while its source was fetched has no decision.
        decisions.extend(checked.decisions.get(&quote.id).cloned());
    }
    Ok(Revalidation::Checked(decisions))
}

/// Checks the quotes already taken from a source against the fetch a new proposal made of it
/// (FR-097), so the source is fetched once. A repository quote is checked only against the same
/// file at the same commit: another commit is another source text, not this quote's.
pub(crate) fn recheck_against(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    fetched: &FetchedSource,
) -> KbResult<()> {
    let path = fetched.extraction.path.as_ref();
    let mut checked = Vec::new();
    for quote in wiki_repo::quotes_of_source(tx, fetched.source.id)? {
        let quote_path = quote.location.as_ref().map(|(path, _)| path);
        if path.is_some() && (quote_path != path || quote.source_version != fetched.version.id) {
            continue;
        }
        let version = source_repo::source_version(tx, quote.source_version)?;
        let observation = Observation::Fetched {
            archive_hash: fetched.version.archive_hash.clone(),
            extraction: fetched.extraction.id,
            quote_found: found_in(env, &fetched.extraction.text, &quote),
        };
        // The proposal recorded the version and extraction of this fetch already.
        apply(tx, env, &quote, &version, &observation, None)?;
        checked.push(quote);
    }
    lift_marks(tx, env, &checked)
}

/// Lifts the `recheck` mark of the claims citing one of the quotes just checked, once the latest
/// check of every present quote of the claim verified it and is not out of date. The mark says
/// that a check is due or failed, so it must not outlast a successful one, whoever asked for it.
fn lift_marks(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    checked: &[StoredQuote],
) -> KbResult<()> {
    let mut claims = BTreeSet::new();
    for quote in checked {
        claims.extend(wiki_repo::claims_citing_quote(tx, quote.id)?);
    }
    for claim in claims {
        let claim = wiki_repo::claim(tx, claim)?;
        if claim.recheck && all_verified(tx, env, &claim)? {
            let claim = claim.id;
            wiki_repo::set_recheck(tx, claim, false)?;
        }
    }
    Ok(())
}

/// A quote verified only when it was taken in, longer ago than its claim stays valid, is as due
/// as before: a check of the claim's other source says nothing about it.
fn all_verified(db: &mut impl Query, env: &Env<'_>, claim: &Claim) -> KbResult<bool> {
    for quote in wiki_repo::quotes_of_claim(db, claim.id)? {
        let QuoteRef::Present(quote) = quote else {
            continue;
        };
        let version = source_repo::source_version(db, quote.source_version)?;
        let checks = recorded_checks(db, &quote)?;
        let state = recheck_state(&quote_record(&quote, &version), &checks);
        let basis = Basis {
            ty: claim.ty,
            // How long the claim itself holds is no matter of its evidence.
            valid_to: None,
            confirmed_at: state.last_success().at,
        };
        let age = env.freshness.assess(env.settings, &basis, env.clock.now());
        if !state.is_verified() || age.is_expired() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn source_of(
    db: &mut impl Query,
    quote: &StoredQuote,
) -> KbResult<(StoredSource, StoredSourceVersion)> {
    let version = source_repo::source_version(db, quote.source_version)?;
    let source = source_repo::source(db, version.source_id)?;
    Ok((source, version))
}

fn permitted(env: &Env<'_>, source: &StoredSource) -> KbResult<bool> {
    Ok(env
        .permit
        .is_permitted(&source.locator)
        .map_err(SourcesError::from)?)
}

/// Fetches the quote's source with no transaction open, then records, in one write, a check of
/// every quote of the same document against that fetch. Returns the decision for each of them.
fn refetch(
    db: &impl Transactions,
    env: &Env<'_>,
    quote: &StoredQuote,
    source: &StoredSource,
    version: &StoredSourceVersion,
) -> KbResult<BTreeMap<QuoteId, RecheckDecision>> {
    let file = match (&source.ty, &quote.location, &version.revision) {
        (SourceType::Repository, Some((path, _)), Some(revision)) => Some(RepositoryFile {
            revision: revision.clone(),
            path: path.clone(),
        }),
        _ => None,
    };
    let known: Vec<SourceVersionId> = db.read(|r| -> KbResult<_> {
        Ok(source_repo::versions_of(r, source.id)?
            .iter()
            .map(|version| version.id)
            .collect())
    })?;
    let source_ref = SourceRef {
        id: source.id,
        locator: &source.locator,
        known_versions: &known,
        keep_full_copy: source.keep_full_copy,
    };
    let fetched = match (source.ty, file.as_ref()) {
        (SourceType::Pdf, _) => {
            pdf_port::archive_pdf_for_recheck(&env.archiver(), env.pdf, &source_ref)
                .map_err(KbError::from)
        }
        _ => fetch(env, &source_ref, source.ty, file.as_ref()),
    };
    let fetched = match fetched {
        Ok(fetched) => Some(fetched),
        // Unreachable: the port failed. A refusal of permission is never read as unreachable.
        Err(KbError::Sources(SourcesError::Port(error)))
            if !matches!(error, PortError::NotPermitted { .. }) =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    let same_document = |candidate: &StoredQuote| {
        candidate.source_version == version.id
            && match (&source.ty, &candidate.location, &quote.location) {
                (SourceType::Repository, Some((candidate_path, _)), Some((quote_path, _))) => {
                    candidate_path == quote_path
                }
                (SourceType::Repository, _, _) => false,
                _ => candidate.location.is_none() && quote.location.is_none(),
            }
    };
    db.write(|tx| -> KbResult<_> {
        let mut quotes = wiki_repo::quotes_of_source(tx, source.id)?;
        quotes.retain(same_document);
        let mut decisions = BTreeMap::new();
        for candidate in &quotes {
            let observation = match &fetched {
                Some(fetched) => Observation::Fetched {
                    archive_hash: archive_hash(tx, fetched)?,
                    extraction: fetched.extraction.id,
                    quote_found: found_in(env, &fetched.extraction.text, candidate),
                },
                None => Observation::Unreachable {
                    full_copy: local_full_copy(tx, env, candidate)?,
                },
            };
            let decision = apply(tx, env, candidate, version, &observation, fetched.as_ref())?;
            decisions.insert(candidate.id, decision);
        }
        lift_marks(tx, env, &quotes)?;
        Ok(decisions)
    })
}

/// Decides on the checks recorded so far and records, in the caller's transaction: the fetched
/// version and extraction, the quote check and the `recheck` mark of the claims citing the quote.
fn apply(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    quote: &StoredQuote,
    version: &StoredSourceVersion,
    observation: &Observation,
    fetched: Option<&SourceFetch>,
) -> KbResult<RecheckDecision> {
    let decision = decide(
        &quote_record(quote, version),
        &recorded_checks(tx, quote)?,
        observation,
    );
    if let Some(fetched) = fetched {
        record_version(tx, env, fetched)?;
    }
    wiki_repo::add_quote_check(
        tx,
        &NewQuoteCheck {
            id: new_id(),
            quote: quote.id,
            check: &decision.check(env.clock.now(), env.device),
            verifier_version: VERIFIER_VERSION,
        },
    )?;
    if decision.marks_claims_for_recheck() {
        for claim in wiki_repo::claims_citing_quote(tx, quote.id)? {
            wiki_repo::set_recheck(tx, claim, true)?;
        }
    }
    Ok(decision)
}

fn archive_hash(db: &mut impl Query, fetched: &SourceFetch) -> KbResult<ArchiveHash> {
    Ok(match &fetched.version {
        Archived::New(version) => version.archive_hash.clone(),
        Archived::Unchanged(id) => source_repo::source_version(db, *id)?.archive_hash,
    })
}

/// The full copy of the quote's version as this device can read it. The bytes must be readable
/// here and have the copy's hash, and the text the quote is looked for in must be one of the
/// version's recorded extractions: the quote's own first, then any other the copy holds. A text
/// the copy does not hold separately is the original bytes, which is right only when they are
/// that extraction's text, so its text hash is compared.
fn local_full_copy(
    db: &mut impl Query,
    env: &Env<'_>,
    quote: &StoredQuote,
) -> KbResult<Option<LocalFullCopy>> {
    let Some(copy) = source_repo::full_copy(db, quote.source_version)? else {
        return Ok(None);
    };
    let Ok(original) = env.blobs.get(&copy.original) else {
        return Ok(None);
    };
    if BlobId::of(&original) != copy.original {
        return Ok(None);
    }
    let mut candidates = vec![quote.source_extraction];
    candidates.extend(
        copy.texts
            .iter()
            .map(|(extraction, _)| *extraction)
            .filter(|extraction| *extraction != quote.source_extraction),
    );
    for extraction in candidates {
        let bytes = match copy.texts.iter().find(|(id, _)| *id == extraction) {
            Some((_, blob)) => match env.blobs.get(blob) {
                Ok(bytes) => bytes,
                Err(_) => continue,
            },
            None => original.clone(),
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let text = ExtractedText::new(text);
        let stored = source_repo::extraction(db, extraction)?.fingerprint;
        let matches = extraction_fingerprint(&text, stored.extractor_version())
            .is_ok_and(|fingerprint| fingerprint.text_hash() == stored.text_hash());
        if matches {
            let found = found_in(env, &text, quote);
            return Ok(Some(LocalFullCopy::read(&original, extraction, found)));
        }
    }
    Ok(None)
}

fn found_in(env: &Env<'_>, text: &ExtractedText, quote: &StoredQuote) -> bool {
    verify_quote(
        text,
        &quote.language,
        &QuoteSubmission {
            text: &quote.text,
            language: &quote.language,
        },
        &VerificationContext::new(env.clock.now(), env.device),
    )
    .is_ok()
}
