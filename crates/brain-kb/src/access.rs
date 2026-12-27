//! The levels of contracts/knowledge-access.md: an agent reads only with `read`, which causes no
//! fetch and no write, proposes and re-checks only with `read_propose`, and never integrates,
//! decides, rates, removes or creates pages. The user and the assistant act with their own rights.

use brain_core::actor::Actor;

use crate::error::{KbError, KbResult};

fn refuse(actor: &Actor, operation: &'static str) -> KbError {
    KbError::NotAllowed {
        actor: actor.kind(),
        operation,
    }
}

pub fn require_read(actor: &Actor, operation: &'static str) -> KbResult<()> {
    if actor.may_read() {
        Ok(())
    } else {
        Err(refuse(actor, operation))
    }
}

pub fn require_propose(actor: &Actor, operation: &'static str) -> KbResult<()> {
    if actor.may_propose() {
        Ok(())
    } else {
        Err(refuse(actor, operation))
    }
}

/// Changes to the wiki's structure stay with the user and the assistant.
pub fn require_own(actor: &Actor, operation: &'static str) -> KbResult<()> {
    if matches!(actor, Actor::Agent { .. }) {
        Err(refuse(actor, operation))
    } else {
        Ok(())
    }
}

/// Permanent removal and other user decisions (FR-061, FR-090).
pub fn require_user(actor: &Actor, operation: &'static str) -> KbResult<()> {
    if actor.may_decide() {
        Ok(())
    } else {
        Err(refuse(actor, operation))
    }
}
