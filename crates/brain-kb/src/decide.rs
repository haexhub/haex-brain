//! The user settles a disagreement (FR-017): trusts one claim, holds both open, records their own
//! position, or dismisses it as a false alarm. Only the user does (FR-090); the content and the
//! sources of the claims stay as they are.

use brain_core::actor::Actor;
use brain_core::conflict::{Decision, Disagreement};
use brain_core::error::ConflictError;
use brain_core::ids::{new_id, DisagreementId};
use brain_core::ports::Timestamp;
use brain_store::db::CrdtTransaction;
use brain_store::{disagreement_repo, wiki_repo};

use crate::access::require_user;
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::view::claim_view;

/// Records the user's decision with its reason and date.
pub fn decide(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    actor: &Actor,
    id: DisagreementId,
    decision: Decision,
    reason: &str,
) -> KbResult<Disagreement> {
    settle(tx, env, actor, id, |disagreement, at| {
        disagreement.decide(actor, decision, reason, at)
    })
}

/// Records that the claims do not contradict each other.
pub fn dismiss(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    actor: &Actor,
    id: DisagreementId,
) -> KbResult<Disagreement> {
    settle(tx, env, actor, id, |disagreement, at| {
        disagreement.dismiss(actor, at)
    })
}

fn settle(
    tx: &mut CrdtTransaction<'_>,
    env: &Env<'_>,
    actor: &Actor,
    id: DisagreementId,
    change: impl FnOnce(&mut Disagreement, Timestamp) -> Result<(), ConflictError>,
) -> KbResult<Disagreement> {
    require_user(actor, "settle a disagreement")?;
    let mut disagreement = disagreement_repo::disagreement(tx, id)?;
    change(&mut disagreement, env.clock.now())
        .map_err(|error| KbError::Invalid(error.to_string()))?;
    disagreement_repo::save_settlement(tx, &disagreement, new_id())?;
    for claim in disagreement.claims {
        // The view works out what the claim is now: another disagreement may still dispute it.
        let view = claim_view(tx, env, claim)?;
        wiki_repo::set_standing(tx, &view.claim)?;
    }
    Ok(disagreement)
}
