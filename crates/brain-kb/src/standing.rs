//! Whether a claim is disputed and how well a fact is supported (FR-015, FR-059): worked out by code
//! from the open disagreements and the independent sources, never by a model. Every view of a
//! claim works it out anew; upkeep and the user's decisions write it to the claim.

use std::collections::BTreeSet;

use brain_core::claim::Claim;
use brain_core::conflict::{Certainty, Disagreement, Rules};
use brain_core::credibility::{self, evidence_status, SourceNode};
use brain_core::ids::{ClaimId, DisagreementId, PageId};
use brain_core::ports::Timestamp;
use brain_store::db::Query;
use brain_store::disagreement_repo::open_disagreements_of;
use brain_store::source_repo::{self, StoredSourceVersion};

use crate::env::Env;
use crate::error::KbResult;
use crate::view::{current_rating, primary_chain};

/// The frames a user confirmed. Nothing records a confirmation yet (Story 3), so no frame keeps claims
/// apart (FR-070).
pub(crate) static CONFIRMED_FRAMES: BTreeSet<PageId> = BTreeSet::new();

/// What two claims are compared by.
pub(crate) fn conflict_rules<'a>(env: &Env<'a>) -> Rules<'a> {
    Rules {
        units: env.vocabulary.units(),
        confirmed_frames: &CONFIRMED_FRAMES,
    }
}

/// An open disagreement as the claim it names shows it. The explanation of a model is left out,
/// since it may repeat words of a quote the reader may not see (FR-076).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDisagreement {
    pub id: DisagreementId,
    /// The claim that says otherwise.
    pub other: ClaimId,
    pub reason: &'static str,
    pub certainty: Certainty,
    pub detected_at: Timestamp,
}

impl OpenDisagreement {
    fn of(claim: ClaimId, open: &Disagreement) -> Self {
        Self {
            id: open.id,
            other: open.other(claim),
            reason: open.reason.as_str(),
            certainty: open.certainty,
            detected_at: open.detected_at,
        }
    }
}

/// Sets the status and the evidence status of `claim` as they are now, and returns its open
/// disagreements.
pub(crate) fn restate(
    db: &mut impl Query,
    rules: &credibility::Rules,
    claim: &mut Claim,
    sources: &[SourceNode],
) -> KbResult<Vec<OpenDisagreement>> {
    let open = open_disagreements_of(db, claim.id)?;
    if open.is_empty() {
        claim.settle(evidence_status(rules, sources));
    } else {
        claim.dispute();
    }
    Ok(open
        .iter()
        .map(|found| OpenDisagreement::of(claim.id, found))
        .collect())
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
