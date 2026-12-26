//! The claim of the data model: its types, class and kind, and the structured value that
//! validators compare with a quote.

mod class;
mod key;
mod structured;
mod types;

pub use class::{ClaimClass, ClaimKind, FactRelease};
pub(crate) use key::{atom_key, atoms_key, fold, value_key};
pub use key::{duplicate_key, free_text_key};
pub use structured::{
    Atom, Measure, OrderRelation, PartialDate, Polarity, Position, StructuredValue, Value,
};
pub use types::{Claim, ClaimStatus, ClaimType, EvidenceStatus};
