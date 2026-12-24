//! Who is calling: the host knows its callers, the facade only needs their `Actor` (FR-090,
//! FR-091). A caller the host does not know is an agent at level `off`, so it is refused every
//! operation until the user grants it a level; it is never taken for the user or the assistant.

use brain_core::actor::{AccessLevel, Actor};
use brain_core::error::PortError;
use brain_core::ports::ActorPort;
use brain_sources::archive::SourcesError;

use crate::error::{KbError, KbResult};

/// The actor behind `caller`, as the host's `ActorPort` knows it. A name the port does not know
/// gives an agent at level `off`; any other failure of the port is returned.
pub fn resolve_actor(port: &dyn ActorPort, caller: &str) -> KbResult<Actor> {
    match port.resolve(caller) {
        Ok(actor) => Ok(actor),
        Err(PortError::NotFound { .. }) => Actor::agent(caller, AccessLevel::Off)
            .map_err(|error| KbError::Invalid(error.to_string())),
        Err(error) => Err(KbError::Sources(SourcesError::Port(error))),
    }
}
