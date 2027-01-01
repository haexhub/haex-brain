//! Model-free facade of the knowledge base: read, search and propose
//! (contracts/knowledge-access.md). No language model takes part (FR-088); every caller, the
//! user, the assistant or another agent, uses the same operations, limited only by its level.

pub mod access;
pub mod actor;
pub mod decide;
pub mod env;
pub mod error;
pub mod full_copy;
pub mod json;
pub mod page_search;
pub mod page_state;
pub mod page_text;
pub mod pages;
pub mod proposals;
pub mod propose;
pub mod ratings;
pub mod read;
pub mod recheck;
pub mod removal;
pub mod sources;
mod standing;
pub mod upkeep;
pub mod view;

pub use env::Env;
pub use error::{KbError, KbResult};
