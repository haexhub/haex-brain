//! Whether a claim is disputed and how well a fact is supported (FR-015, FR-059): worked out by code
//! from the open disagreements and the independent sources, never by a model. Every view of a
//! claim works it out anew; upkeep and the user's decisions write it to the claim.

use brain_core::claim::Claim;
use brain_core::credibility::{evidence_status, Rules, SourceNode};
use brain_store::db::Query;
use brain_store::disagreement_repo::is_disputed;
use brain_store::source_repo::{self, StoredSourceVersion};

use crate::env::Env;
use crate::error::KbResult;
use crate::view::{current_rating, primary_chain};

/// Sets the status and the evidence status of `claim` as they are now.
pub(crate) fn restate(
    db: &mut impl Query,
    rules: &Rules,
    claim: &mut Claim,
    sources: &[SourceNode],
) -> KbResult<()> {
    if is_disputed(db, claim.id)? {
        claim.dispute();
    } else {
        claim.settle(evidence_status(rules, sources));
    }
    Ok(())
}

/// The source of `version` with its current rating and the sources it repeats.
pub(crate) fn source_node(
    db: &mut impl Query,
    env: &Env<'_>,
    version: &StoredSourceVersion,
) -> KbResult<SourceNode> {
    let id = version.source_id;
    let relies_on = source_repo::relies_on(db, id)?;
    Ok(SourceNode {
        id,
        relies_on: primary_chain(db, id, &relies_on)?
            .iter()
            .map(|source| source.id)
            .collect(),
        rating: current_rating(env, &source_repo::ratings(db, id)?, version),
    })
}
