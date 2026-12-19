//! Listing proposals (contracts/knowledge-access.md, `proposals`): an agent and the assistant see
//! only the proposals they made, the user sees all, each with its stage and check results
//! (FR-090, FR-091). Listing needs the level that proposing needs.

use brain_core::actor::Actor;
use brain_core::intake::Stage;
use brain_store::db::Raw;
use brain_store::wiki_repo::{self, MadeBy, StoredProposal};
use rusqlite::Connection;

use crate::access::require_propose;
use crate::error::KbResult;

/// The proposals `actor` may inspect, only those at `stage` when one is given, by proposal id.
/// An agent is known by its name and the assistant by its kind, whatever level or model identity
/// it proposed with.
pub fn proposals(
    conn: &Connection,
    actor: &Actor,
    stage: Option<Stage>,
) -> KbResult<Vec<StoredProposal>> {
    require_propose(actor, "list proposals")?;
    let made_by = match actor {
        Actor::User => MadeBy::Anyone,
        Actor::Assistant { .. } => MadeBy::Assistant,
        Actor::Agent { name, .. } => MadeBy::Agent(name),
    };
    Ok(wiki_repo::proposals(&mut Raw(conn), made_by, stage)?)
}
