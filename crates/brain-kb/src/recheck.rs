//! Revalidation of a claim by fetching its sources again (FR-049, FR-097, FR-098): permission
//! first, fetch through `brain-sources`, look for the quote in the text in memory, let
//! `brain-core::recheck` decide, and record the check, a new version or extraction, and the
//! `recheck` mark of the claims citing the quote. Excerpts are never touched.

use brain_core::error::PortError;
use brain_core::ids::{ArchiveHash, ClaimId, SourceVersionId};
use brain_core::quote::{verify_quote, QuoteSubmission, VerificationContext, VERIFIER_VERSION};
use brain_core::recheck::{decide, Observation, RecheckDecision};
use brain_sources::archive::{Archived, SourceFetch, SourceRef, SourcesError};
use brain_store::source_repo::{self, SourceType, StoredSource, StoredSourceVersion};
use brain_store::wiki_repo::{self, NewQuoteCheck, QuoteRef, StoredQuote};
use rusqlite::Connection;
use uuid::Uuid;

use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::sources::{fetch, record_version, RepositoryFile};
use crate::view::{quote_record, recorded_checks};

/// What a revalidation did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revalidation {
    /// Every present quote was checked again; the decisions in quote order.
    Checked(Vec<RecheckDecision>),
    /// A source of the claim may not be fetched (FR-028); nothing was fetched.
    NotPermitted { locator: String },
}

/// Checks every present quote of a claim against its source fetched again. Permission is asked
/// for all sources before the first fetch, so a claim with one forbidden source fetches nothing.
pub(crate) fn revalidate_claim(
    conn: &mut Connection,
    env: &Env<'_>,
    claim: ClaimId,
) -> KbResult<Revalidation> {
    let mut quotes = Vec::new();
    for quote in wiki_repo::quotes_of_claim(conn, claim)? {
        if let QuoteRef::Present(quote) = quote {
            let version = source_repo::source_version(conn, quote.source_version)?;
            let source = source_repo::source(conn, version.source_id)?;
            if !env
                .permit
                .is_permitted(&source.locator)
                .map_err(SourcesError::from)?
            {
                return Ok(Revalidation::NotPermitted {
                    locator: source.locator,
                });
            }
            quotes.push((*quote, source, version));
        }
    }
    let mut decisions = Vec::new();
    for (quote, source, version) in &quotes {
        decisions.push(recheck_quote(conn, env, quote, source, version)?);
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

fn recheck_quote(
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
    let known: Vec<SourceVersionId> = source_repo::versions_of(conn, source.id)?
        .iter()
        .map(|version| version.id)
        .collect();
    let source_ref = SourceRef {
        id: source.id,
        locator: &source.locator,
        known_versions: &known,
        keep_full_copy: source.keep_full_copy,
    };
    let fetched = match fetch(env, &source_ref, source.ty, file.as_ref()) {
        Ok(fetched) => Some(fetched),
        // Unreachable: the port failed. A refusal of permission is never read as unreachable.
        Err(KbError::Sources(SourcesError::Port(error)))
            if !matches!(error, PortError::NotPermitted { .. }) =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    let observation = match &fetched {
        Some(fetched) => Observation::Fetched {
            archive_hash: archive_hash(conn, fetched)?,
            extraction: fetched.extraction.id,
            quote_found: quote_found(env, fetched, quote),
        },
        None => Observation::Unreachable { full_copy: None },
    };
    let decision = decide(
        &quote_record(quote, version),
        &recorded_checks(conn, quote)?,
        &observation,
    );
    let tx = conn.transaction()?;
    if let Some(fetched) = &fetched {
        record_version(&tx, env, fetched)?;
    }
    wiki_repo::add_quote_check(
        &tx,
        &NewQuoteCheck {
            id: Uuid::new_v4(),
            quote: quote.id,
            check: &decision.check(env.clock.now(), env.device),
            verifier_version: VERIFIER_VERSION,
        },
    )?;
    if decision.marks_claims_for_recheck() {
        for claim in wiki_repo::claims_citing_quote(&tx, quote.id)? {
            wiki_repo::set_recheck(&tx, claim, true)?;
        }
    }
    tx.commit()?;
    Ok(decision)
}

fn archive_hash(conn: &Connection, fetched: &SourceFetch) -> KbResult<ArchiveHash> {
    Ok(match &fetched.version {
        Archived::New(version) => version.archive_hash.clone(),
        Archived::Unchanged(id) => source_repo::source_version(conn, *id)?.archive_hash,
    })
}

fn quote_found(env: &Env<'_>, fetched: &SourceFetch, quote: &StoredQuote) -> bool {
    verify_quote(
        &fetched.extraction.text,
        &quote.language,
        &QuoteSubmission {
            text: &quote.text,
            language: &quote.language,
        },
        &VerificationContext::new(env.clock.now(), env.device),
    )
    .is_ok()
}
