//! Routine upkeep (FR-048, FR-050): after every intake and at host start, with no schedule and no
//! question to the user, the maintenance decisions of `brain-core` are made over the whole wiki
//! and their states written through `brain-store`. An expired claim is marked to be rechecked;
//! duplicates, unlinked pages and claims without support are derived states that are recomputed
//! on every run and returned for display. Contradictions no intake could see are recorded: between
//! claims taken in before contradictions were checked, or on two devices before they synced (FR-014,
//! FR-041). The status and the evidence status of each claim are
//! brought up to date with the open disagreements and the sources, which another device or a new
//! rating may have changed (FR-059). Nothing is deleted.

use std::collections::BTreeMap;

use brain_core::claim::Claim;
use brain_core::conflict::detect_unknown;
use brain_core::credibility::SourceNode;
use brain_core::ids::{ClaimId, SourceId};
use brain_core::maintenance::{decide, ClaimState, Decision, PageState, Subject, VisibleState};
use brain_core::ports::Timestamp;
use brain_core::recheck::recheck_state;
use brain_store::db::{CrdtTransaction, Query};
use brain_store::disagreement_repo::{add_disagreement, known_disagreements};
use brain_store::source_repo;
use brain_store::wiki_repo::{self, PageKind, QuoteRef};

use crate::env::Env;
use crate::error::KbResult;
use crate::standing::{conflict_rules, restate, source_node};
use crate::view::{quote_record, recorded_checks};

/// A claim with what only the store knows, owned so that the states can borrow it.
struct ClaimFacts {
    claim: Claim,
    confirmed_at: Timestamp,
    supports: usize,
    duplicate_key: Option<String>,
}

/// Makes the upkeep decisions for every wiki, writes the `recheck` mark of expired claims,
/// the disagreements nobody recorded yet and the current status of every claim.
/// Returns every decision, in the fixed order of `brain-core`. Reads and writes in the host's
/// transaction `tx`.
pub fn run(tx: &mut CrdtTransaction<'_>, env: &Env<'_>) -> KbResult<Vec<Decision>> {
    let mut facts = Vec::new();
    let mut pages = Vec::new();
    let mut nodes = BTreeMap::new();
    let known = known_disagreements(tx)?;
    let rules = conflict_rules(env);
    for expert in wiki_repo::experts(tx)? {
        // First, so that the claims below are read with what this finds.
        let compared = wiki_repo::compared_claims(tx, expert.wiki_id)?;
        for found in detect_unknown(&rules, &compared, &known, env.clock.now()) {
            add_disagreement(tx, &found)?;
        }
        let keys: BTreeMap<ClaimId, String> = wiki_repo::existing_claims(tx, expert.wiki_id)?
            .into_iter()
            .map(|existing| {
                // Equal content counts as a duplicate only within one wiki and under the same
                // frames, as the duplicate check of intake compares it.
                let frames: Vec<String> = existing.frames.iter().map(ToString::to_string).collect();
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
        for page in wiki_repo::pages_of_wiki(tx, expert.wiki_id)? {
            pages.push(PageState {
                id: page.id,
                inbound_links: wiki_repo::inbound_links(tx, page.id)?,
                entry_point: page.kind == PageKind::Overview,
            });
            for claim in wiki_repo::claims_of_page(tx, page.id)? {
                let claim = claim_facts(tx, env, claim, &keys, &mut nodes)?;
                wiki_repo::set_standing(tx, &claim.claim)?;
                facts.push(claim);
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
    for decision in &decisions {
        if let (Subject::Claim(claim), VisibleState::Recheck) = (decision.subject, decision.state) {
            wiki_repo::set_recheck(tx, claim, true)?;
        }
    }
    Ok(decisions)
}

fn claim_facts(
    db: &mut impl Query,
    env: &Env<'_>,
    mut claim: Claim,
    keys: &BTreeMap<ClaimId, String>,
    nodes: &mut BTreeMap<SourceId, SourceNode>,
) -> KbResult<ClaimFacts> {
    let mut supports = 0;
    let mut sources = Vec::new();
    let mut confirmed_at = claim.recorded_at;
    for quote in wiki_repo::quotes_of_claim(db, claim.id)? {
        let QuoteRef::Present(quote) = quote else {
            continue;
        };
        supports += 1;
        let version = source_repo::source_version(db, quote.source_version)?;
        let state = recheck_state(
            &quote_record(&quote, &version),
            &recorded_checks(db, &quote)?,
        );
        confirmed_at = confirmed_at.max(Some(state.last_success().at));
        let node = match nodes.get(&version.source_id) {
            Some(node) => node.clone(),
            None => source_node(db, env, &version)?,
        };
        nodes.insert(node.id, node.clone());
        sources.push(node);
    }
    restate(db, env.rules, &mut claim, &sources)?;
    Ok(ClaimFacts {
        duplicate_key: keys.get(&claim.id).cloned(),
        confirmed_at: confirmed_at.unwrap_or(Timestamp::from_unix_seconds(0)),
        supports,
        claim,
    })
}
