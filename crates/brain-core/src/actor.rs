//! Who is calling (FR-091). Recorded on every proposal, access, intake decision and run.

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;
use crate::ids::ModelIdentityId;

#[cfg(test)]
#[path = "actor_tests.rs"]
mod actor_tests;

/// The level the user granted a named agent. Off by default; never more than read and propose
/// (FR-090).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    Off,
    Read,
    ReadPropose,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Actor {
    User,
    Assistant { model_identity_id: ModelIdentityId },
    Agent { name: String, level: AccessLevel },
}

impl Actor {
    pub fn agent(name: &str, level: AccessLevel) -> Result<Self, ValidationError> {
        if name.trim().is_empty() {
            return Err(ValidationError::EmptyField("agent name"));
        }
        Ok(Self::Agent {
            name: name.to_owned(),
            level,
        })
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant { .. } => "assistant",
            Self::Agent { .. } => "agent",
        }
    }

    pub fn may_read(&self) -> bool {
        match self {
            Self::Agent { level, .. } => *level >= AccessLevel::Read,
            _ => true,
        }
    }

    pub fn may_propose(&self) -> bool {
        match self {
            Self::Agent { level, .. } => *level >= AccessLevel::ReadPropose,
            _ => true,
        }
    }

    /// Deciding disagreements, rating, removing and exporting stay with the user.
    pub fn may_decide(&self) -> bool {
        matches!(self, Self::User)
    }
}
