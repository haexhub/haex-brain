//! SQLite repositories over a given connection, and the schema they run on.
//!
//! The store persists decisions that `brain-core` has already made; it holds no domain logic and
//! no file or clock access. Files go through `BlobPort`, time comes from `ClockPort`.

pub mod archive_report;
mod codec;
pub mod db;
pub mod disagreement_repo;
pub mod error;
pub mod fts;
pub mod history_removal;
pub mod migrate;
pub mod model_repo;
pub mod page_fts;
pub mod source_repo;
pub mod time;
pub mod wiki_repo;

pub use error::{StoreError, StoreResult};
