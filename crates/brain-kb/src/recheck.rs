//! Revalidation of a claim by fetching its sources again (FR-049, FR-097, FR-098): permission
//! first, fetch through `brain-sources`, look for the quote in the text in memory, let
//! `brain-core::recheck` decide, and record the check, a new version or extraction, and the
//! `recheck` mark of the claims citing the quote. Excerpts are never touched.
//!
//! When the source cannot be fetched, a full copy of the quote's version stands in for it only
//! if this device can read its bytes and they have the version's hash; a synchronised full-copy
//! row without such bytes leaves the source unreachable (FR-098).

use brain_core::actor::Actor;
use brain_core::error::PortError;
use brain_core::ids::{new_id, ArchiveHash, BlobId, ClaimId, QuoteId, SourceVersionId};
use brain_core::quote::{
    extraction_fingerprint, verify_quote, ExtractedText, QuoteSubmission, VerificationContext,
    VERIFIER_VERSION,
};
use brain_core::recheck::{decide, LocalFullCopy, Observation, RecheckDecision};
use brain_sources::archive::{Archived, SourceFetch, SourceRef, SourcesError};
use brain_sources::pdf_port;
use brain_store::db::Raw;
use brain_store::source_repo::{self, SourceType, StoredSource, StoredSourceVersion};
use brain_store::wiki_repo::{self, NewQuoteCheck, QuoteRef, StoredQuote};
use brain_store::StoreError;
use rusqlite::Connection;

use crate::access::require_read;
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

/// Checks one quote against its source fetched again (FR-097). A quote that was permanently
/// removed cannot be checked.
pub fn recheck_quote(
    conn: &mut Connection,
    env: &Env<'_>,
    actor: &Actor,
    quote: QuoteId,
) -> KbResult<Revalidation> {
    require_read(actor, "re-check a quote")?;
    let quote = match wiki_repo::quote(&mut Raw(conn), quote)? {
        QuoteRef::Present(quote) => *quote,
        QuoteRef::Removed(marker) => {
            return Err(StoreError::Removed {
                what: "quote",
                id: marker.id,
            }
            .into())
        }
    };
    let (source, version) = source_of(conn, &quote)?;
    if !permitted(env, &source)? {
        return Ok(Revalidation::NotPermitted {
            locator: source.locator,
        });
    }
    let decision = refetch(conn, env, &quote, &source, &version)?;
    Ok(Revalidation::Checked(vec![decision]))
}

/// Checks every present quote of a claim against its source fetched again. Permission is asked
/// for all sources before the first fetch, so a claim with one forbidden source fetches nothing.
pub(crate) fn revalidate_claim(
    conn: &mut Connection,
    env: &Env<'_>,
    claim: ClaimId,
) -> KbResult<Revalidation> {
    let mut quotes = Vec::new();
    for quote in wiki_repo::quotes_of_claim(&mut Raw(conn), claim)? {
        if let QuoteRef::Present(quote) = quote {
            let (source, version) = source_of(conn, &quote)?;
            if !permitted(env, &source)? {
                return Ok(Revalidation::NotPermitted {
                    locator: source.locator,
                });
            }
            quotes.push((*quote, source, version));
        }
    }
    let mut decisions = Vec::new();
    for (quote, source, version) in &quotes {
        decisions.push(refetch(conn, env, quote, source, version)?);
    }
    // Every quote verified again: the claim is confirmed now, so a mark set for its age is lifted.
    let confirmed = !decisions.is_empty()
        && decisions.iter().all(|decision| {
            matches!(
                decision,
                RecheckDecision::Verified { .. } | RecheckDecision::VerifiedAgainstFullCopy { .. }
            )
        });
    if confirmed {
        wiki_repo::set_recheck(conn, claim, false)?;
    }
    Ok(Revalidation::Checked(decisions))
}

/// Checks the quotes already taken from a source against the fetch a new proposal made of it
/// (FR-097), so the source is fetched once. A repository quote is checked only against the same
/// file at the same commit: another commit is another source text, not this quote's.
pub(crate) fn recheck_against(
    conn: &mut Connection,
    env: &Env<'_>,
    fetched: &FetchedSource,
) -> KbResult<()> {
    let path = fetched.extraction.path.as_ref();
    for quote in wiki_repo::quotes_of_source(&mut Raw(conn), fetched.source.id)? {
        let quote_path = quote.location.as_ref().map(|(path, _)| path);
        if path.is_some() && (quote_path != path || quote.source_version != fetched.version.id) {
            continue;
        }
        let version = source_repo::source_version(&mut Raw(conn), quote.source_version)?;
        let observation = Observation::Fetched {
            archive_hash: fetched.version.archive_hash.clone(),
            extraction: fetched.extraction.id,
            quote_found: found_in(env, &fetched.extraction.text, &quote),
        };
        // The proposal recorded the version and extraction of this fetch already.
        apply(conn, env, &quote, &version, &observation, None)?;
    }
    Ok(())
}

fn source_of(
    conn: &Connection,
    quote: &StoredQuote,
) -> KbResult<(StoredSource, StoredSourceVersion)> {
    let version = source_repo::source_version(&mut Raw(conn), quote.source_version)?;
    let source = source_repo::source(&mut Raw(conn), version.source_id)?;
    Ok((source, version))
}

fn permitted(env: &Env<'_>, source: &StoredSource) -> KbResult<bool> {
    Ok(env
        .permit
        .is_permitted(&source.locator)
        .map_err(SourcesError::from)?)
}

fn refetch(
    conn: &mut Connection,
    env: &Env<'_>,
    quote: &StoredQuote,
    source: &StoredSource,
    version: &StoredSourceVersion,
) -> KbResult<RecheckDecision> {
    let file = match (&source.ty, &quote.location, &version.revision) {
        (SourceType::Repository, Some((path, _)), Some(revision)) => Some(RepositoryFile {
            revision: revision.clone(),
            path: path.clone(),
        }),
        _ => None,
    };
    let known: Vec<SourceVersionId> = source_repo::versions_of(&mut Raw(conn), source.id)?
        .iter()
        .map(|version| version.id)
        .collect();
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
    let quotes = wiki_repo::quotes_of_source(&mut Raw(conn), source.id)?;
    let same_document = |candidate: &&StoredQuote| {
        candidate.source_version == version.id
            && match (&source.ty, &candidate.location, &quote.location) {
                (SourceType::Repository, Some((candidate_path, _)), Some((quote_path, _))) => {
                    candidate_path == quote_path
                }
                (SourceType::Repository, _, _) => false,
                _ => candidate.location.is_none() && quote.location.is_none(),
            }
    };
    let mut target_decision = None;
    for candidate in quotes.iter().filter(same_document) {
        let observation = match &fetched {
            Some(fetched) => Observation::Fetched {
                archive_hash: archive_hash(conn, fetched)?,
                extraction: fetched.extraction.id,
                quote_found: found_in(env, &fetched.extraction.text, candidate),
            },
            None => Observation::Unreachable {
                full_copy: local_full_copy(conn, env, candidate)?,
            },
        };
        let decision = apply(
            conn,
            env,
            candidate,
            version,
            &observation,
            fetched.as_ref(),
        )?;
        if candidate.id == quote.id {
            target_decision = Some(decision);
        }
    }
    target_decision.ok_or_else(|| {
        KbError::Invalid(format!(
            "quote {} was not found among source quotes",
            quote.id
        ))
    })
}

/// Decides and records in one transaction: the fetched version and extraction, the quote check
/// and the `recheck` mark of the claims citing the quote.
fn apply(
    conn: &mut Connection,
    env: &Env<'_>,
    quote: &StoredQuote,
    version: &StoredSourceVersion,
    observation: &Observation,
    fetched: Option<&SourceFetch>,
) -> KbResult<RecheckDecision> {
    let decision = decide(
        &quote_record(quote, version),
        &recorded_checks(conn, quote)?,
        observation,
    );
    let tx = conn.transaction()?;
    if let Some(fetched) = fetched {
        record_version(&tx, env, fetched)?;
    }
    wiki_repo::add_quote_check(
        &tx,
        &NewQuoteCheck {
            id: new_id(),
            quote: quote.id,
            check: &decision.check(env.clock.now(), env.device),
            verifier_version: VERIFIER_VERSION,
        },
    )?;
    if decision.marks_claims_for_recheck() {
        for claim in wiki_repo::claims_citing_quote(&mut Raw(&tx), quote.id)? {
            wiki_repo::set_recheck(&tx, claim, true)?;
        }
    }
    tx.commit()?;
    Ok(decision)
}

fn archive_hash(conn: &Connection, fetched: &SourceFetch) -> KbResult<ArchiveHash> {
    Ok(match &fetched.version {
        Archived::New(version) => version.archive_hash.clone(),
        Archived::Unchanged(id) => source_repo::source_version(&mut Raw(conn), *id)?.archive_hash,
    })
}

/// The full copy of the quote's version as this device can read it. The bytes must be readable
/// here and have the copy's hash, and the text the quote is looked for in must be one of the
/// version's recorded extractions: the quote's own first, then any other the copy holds. A text
/// the copy does not hold separately is the original bytes, which is right only when they are
/// that extraction's text, so its text hash is compared.
fn local_full_copy(
    conn: &Connection,
    env: &Env<'_>,
    quote: &StoredQuote,
) -> KbResult<Option<LocalFullCopy>> {
    let Some(copy) = source_repo::full_copy(&mut Raw(conn), quote.source_version)? else {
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
        let stored = source_repo::extraction(&mut Raw(conn), extraction)?.fingerprint;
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
