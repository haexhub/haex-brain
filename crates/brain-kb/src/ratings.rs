//! The user's credibility rating of a source (FR-009, FR-044): appended to the rating history,
//! never replacing a rating; the user's latest rating outranks every rule rating where ratings
//! are read. Only the user rates (FR-090).

use brain_core::actor::Actor;
use brain_core::credibility::{Level, Rating};
use brain_core::ids::{new_id, SourceId};
use brain_store::db::Raw;
use brain_store::source_repo;
use rusqlite::Connection;

use crate::access::require_user;
use crate::env::Env;
use crate::error::{KbError, KbResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRating {
    /// The rating just recorded.
    pub rating: Rating,
    /// Every rating of the source, oldest first, the new one included.
    pub history: Vec<Rating>,
}

/// Records the user's rating of `source` at the time of the clock port.
pub fn rate_source(
    conn: &Connection,
    env: &Env<'_>,
    actor: &Actor,
    source: SourceId,
    level: Level,
    reasons: &[String],
) -> KbResult<SourceRating> {
    require_user(actor, "rate a source")?;
    source_repo::source(&mut Raw(conn), source)?;
    let rating = Rating::by_user(level, reasons, env.clock.now())
        .map_err(|error| KbError::Invalid(error.to_string()))?;
    source_repo::add_rating(conn, new_id(), source, &rating)?;
    Ok(SourceRating {
        history: source_repo::ratings(&mut Raw(conn), source)?,
        rating,
    })
}
