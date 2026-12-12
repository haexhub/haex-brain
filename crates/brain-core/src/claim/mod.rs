//! The claim of the data model: its types, class and kind, and the structured value that
//! validators compare with a quote.

mod class;
mod types;

pub use class::{ClaimClass, ClaimKind, FactRelease};
pub use types::{Claim, ClaimStatus, ClaimType, EvidenceStatus};
