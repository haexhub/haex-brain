//! Routine upkeep (FR-048, FR-050): after every intake and at host start, with no schedule and no
//! question to the user, the maintenance decisions of `brain-core` are made over the whole wiki
//! and their states written through `brain-store`. An expired claim is marked to be rechecked;
//! duplicates, unlinked pages and claims without support are derived states that are recomputed
//! on every run and returned for display. Nothing is deleted.

use std::collections::BTreeMap;

use brain_core::claim::Claim;
use brain_core::ids::ClaimId;
use brain_core::maintenance::{decide, ClaimState, Decision, PageState, Subject, VisibleState};
use brain_core::ports::Timestamp;
use brain_core::recheck::recheck_state;
use brain_store::db::Raw;
use brain_store::source_repo;
use brain_store::wiki_repo::{self, PageKind, QuoteRef};
use rusqlite::Connection;

use crate::env::Env;
use crate::error::KbResult;
use crate::view::{quote_record, recorded_checks};

/// A claim with what only the store knows, owned so that the states can borrow it.
struct ClaimFacts {
    claim: Claim,
    confirmed_at: Timestamp,
    supports: usize,
    duplicate_key: Option<String>,
}

/// Makes the upkeep decisions for every wiki and writes the `recheck` mark of expired claims.
/// Returns every decision, in the fixed order of `brain-core`.
pub fn run(conn: &mut Connection, env: &Env<'_>) -> KbResult<Vec<Decision>> {
    let mut facts = Vec::new();
    let mut pages = Vec::new();
    for expert in wiki_repo::experts(&mut Raw(conn))? {
        let keys: BTreeMap<ClaimId, String> =
            wiki_repo::existing_claims(&mut Raw(conn), expert.wiki_id)?
                .into_iter()
                .map(|existing| {
                    // Equal content counts as a duplicate only within one wiki and under the same
                    // frames, as the duplicate check of intake compares it.
                    let frames: Vec<String> =
                        existing.frames.iter().map(ToString::to_string).collect();
                    let key = format!(
                        "{}|{}|{}|{}",
                        expert.wiki_id,
                        existing.key,
                        existing.frame_independent,
                        frames.join(",")
                    );
                    (existing.id, key)
                })
                .collect();
        for page in wiki_repo::pages_of_wiki(&mut Raw(conn), expert.wiki_id)? {
            pages.push(PageState {
                id: page.id,
                inbound_links: wiki_repo::inbound_links(&mut Raw(conn), page.id)?,
                entry_point: page.kind == PageKind::Overview,
            });
            for claim in wiki_repo::claims_of_page(&mut Raw(conn), page.id)? {
                facts.push(claim_facts(conn, claim, &keys)?);
            }
        }
    }
    let states: Vec<ClaimState<'_>> = facts
        .iter()
        .map(|facts| ClaimState {
            claim: &facts.claim,
            confirmed_at: facts.confirmed_at,
            supports: facts.supports,
            duplicate_key: facts.duplicate_key.as_deref(),
        })
        .collect();
    let decisions = decide(
        env.freshness,
        env.settings,
        env.clock.now(),
        &states,
        &pages,
    );
    let tx = conn.transaction()?;
    for decision in &decisions {
        if let (Subject::Claim(claim), VisibleState::Recheck) = (decision.subject, decision.state) {
            wiki_repo::set_recheck(&tx, claim, true)?;
        }
    }
    tx.commit()?;
    Ok(decisions)
}

fn claim_facts(
    conn: &Connection,
    claim: Claim,
    keys: &BTreeMap<ClaimId, String>,
) -> KbResult<ClaimFacts> {
    let mut supports = 0;
    let mut confirmed_at = claim.recorded_at;
    for quote in wiki_repo::quotes_of_claim(&mut Raw(conn), claim.id)? {
        let QuoteRef::Present(quote) = quote else {
            continue;
        };
        supports += 1;
        let version = source_repo::source_version(&mut Raw(conn), quote.source_version)?;
        let state = recheck_state(
            &quote_record(&quote, &version),
            &recorded_checks(conn, &quote)?,
        );
        confirmed_at = confirmed_at.max(Some(state.last_success().at));
    }
    Ok(ClaimFacts {
        duplicate_key: keys.get(&claim.id).cloned(),
        confirmed_at: confirmed_at.unwrap_or(Timestamp::from_unix_seconds(0)),
        supports,
        claim,
    })
}
