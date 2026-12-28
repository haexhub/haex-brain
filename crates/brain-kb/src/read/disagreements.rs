//! Disagreements with both claims in full: the open ones, and for the user and the assistant also
//! the settled ones, so that a decision can be found again and corrected (FR-017).

use brain_core::actor::Actor;
use brain_core::conflict::{Disagreement, Reason, Status};
use brain_store::db::Query;
use brain_store::disagreement_repo;

use super::{expert_wiki, where_from};
use crate::access::{require_own, require_read};
use crate::env::Env;
use crate::error::KbResult;
use crate::view::ClaimView;

/// A disagreement with both claims in full (FR-016).
#[derive(Debug, Clone)]
pub struct DisagreementView {
    pub disagreement: Disagreement,
    /// In the order of `disagreement.claims`.
    pub claims: [ClaimView; 2],
    /// Settlements a later one replaced, oldest first.
    pub replaced: Vec<Status>,
}

/// The open disagreements, oldest first, only those of `expert` when one is given. An agent gets no
/// explanation of a model: it may repeat words of a quote the agent may not see (FR-076).
pub fn disagreements(
    db: &mut impl Query,
    env: &Env<'_>,
    actor: &Actor,
    expert: Option<&str>,
) -> KbResult<Vec<DisagreementView>> {
    require_read(actor, "list disagreements")?;
    let wiki = expert_wiki(db, expert)?;
    let found = disagreement_repo::open_disagreements(db, wiki)?;
    views(db, env, actor, found)
}

/// Like [`disagreements`], with the settled ones. The user's decisions and reasons are for the user
/// and their assistant only.
pub fn all_disagreements(
    db: &mut impl Query,
    env: &Env<'_>,
    actor: &Actor,
    expert: Option<&str>,
) -> KbResult<Vec<DisagreementView>> {
    require_own(actor, "list settled disagreements")?;
    let wiki = expert_wiki(db, expert)?;
    let found = disagreement_repo::all_disagreements(db, wiki)?;
    views(db, env, actor, found)
}

fn views(
    db: &mut impl Query,
    env: &Env<'_>,
    actor: &Actor,
    found: Vec<Disagreement>,
) -> KbResult<Vec<DisagreementView>> {
    found
        .into_iter()
        .map(|mut disagreement| {
            if let (Actor::Agent { .. }, Reason::Suggested { explanation, .. }) =
                (actor, &mut disagreement.reason)
            {
                explanation.clear();
            }
            let [a, b] = disagreement.claims;
            let replaced = match disagreement.status {
                Status::Open => Vec::new(),
                _ => disagreement_repo::replaced_settlements(db, disagreement.id)?,
            };
            Ok(DisagreementView {
                claims: [
                    where_from(db, env, actor, a)?,
                    where_from(db, env, actor, b)?,
                ],
                disagreement,
                replaced,
            })
        })
        .collect()
}
