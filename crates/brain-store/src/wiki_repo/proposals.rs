//! The recorded proposals read back with their stage and check results, filtered by actor and stage.

use brain_core::actor::Actor;
use brain_core::ids::ClaimId;
use brain_core::intake::Stage;
use brain_core::ports::Timestamp;
use rusqlite::params;
use serde_json::Value;
use uuid::Uuid;

use crate::codec::{actor_from, from_json, timestamp, uuid};
use crate::db::Query;
use crate::error::{StoreError, StoreResult};

/// Whose proposals a listing holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MadeBy<'a> {
    Anyone,
    /// The assistant, with any model identity.
    Assistant,
    /// The agent with this name, at any level.
    Agent(&'a str),
}

/// A recorded proposal with its stage and check results.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredProposal {
    pub id: Uuid,
    pub actor: Actor,
    pub stage: Stage,
    pub check_results: Value,
    pub rejection_reason: Option<String>,
    pub claim_id: Option<ClaimId>,
    pub proposed_at: Timestamp,
}

/// The proposals made by `made_by`, only those at `stage` when one is given, by id.
pub fn proposals(
    db: &mut impl Query,
    made_by: MadeBy<'_>,
    stage: Option<Stage>,
) -> StoreResult<Vec<StoredProposal>> {
    let (kind, name) = match made_by {
        MadeBy::Anyone => (None, None),
        MadeBy::Assistant => (Some("assistant"), None),
        MadeBy::Agent(name) => (Some("agent"), Some(name)),
    };
    let rows = db.query_map(
        "SELECT id, actor_kind, actor_ref, actor_level, stage, check_results, rejection_reason,
                claim_id, proposed_at
         FROM proposal
         WHERE (?1 IS NULL OR actor_kind = ?1) AND (?2 IS NULL OR actor_ref = ?2)
           AND (?3 IS NULL OR stage = ?3)
         ORDER BY id",
        params![kind, name, stage.map(|s| s.as_str())],
        |row| {
            Ok((
                [
                    row.get::<_, String>(0)?,
                    row.get(1)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(8)?,
                ],
                [
                    row.get::<_, Option<String>>(2)?,
                    row.get(3)?,
                    row.get(6)?,
                    row.get(7)?,
                ],
            ))
        },
    )?;
    rows.into_iter()
        .map(
            |([id, kind, stage, checks, at], [reference, level, reason, claim])| {
                Ok(StoredProposal {
                    id: uuid("proposal id", &id)?,
                    actor: actor_from(&kind, reference, level)?,
                    stage: Stage::parse(&stage).ok_or_else(|| StoreError::Corrupt {
                        field: "proposal stage",
                        reason: stage.clone(),
                    })?,
                    check_results: from_json("check results", &checks)?,
                    rejection_reason: reason,
                    claim_id: claim
                        .map(|c| uuid("claim id", &c).map(ClaimId::from_uuid))
                        .transpose()?,
                    proposed_at: timestamp("proposed_at", &at)?,
                })
            },
        )
        .collect()
}
