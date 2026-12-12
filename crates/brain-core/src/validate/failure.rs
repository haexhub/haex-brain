//! Why a claim fails its type validation, and what it passes with. Every failure is typed, so
//! a rejection can be shown, counted and tested without reading prose.

use thiserror::Error;

use crate::claim::{ClaimKind, ClaimType};
use crate::error::LangError;
use crate::lang::HedgeKind;

/// The part of a claim a failure is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Subject,
    Property,
    Value,
    Scope,
    Qualifier,
    Holder,
    Date,
    Version,
}

impl std::fmt::Display for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Subject => "subject",
            Self::Property => "property",
            Self::Value => "value",
            Self::Scope => "scope",
            Self::Qualifier => "qualifier",
            Self::Holder => "holder",
            Self::Date => "date",
            Self::Version => "version",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Error)]
pub enum ValidationFailure {
    #[error(transparent)]
    Lang(#[from] LangError),
    #[error("a {ty:?} claim needs {expected} as its value")]
    WrongShape {
        ty: ClaimType,
        expected: &'static str,
    },
    #[error("unknown controlled term {0:?}")]
    UnknownTerm(String),
    #[error("unknown unit {0:?}")]
    UnknownUnit(String),
    #[error("the {0} is blank")]
    EmptyPhrase(Part),
    #[error("the {part} {what:?} is not supported by the quote")]
    Unsupported { part: Part, what: String },
    #[error("the {part} {what:?} is not bound to the value in the quote: {reason}")]
    NotBound {
        part: Part,
        what: String,
        reason: &'static str,
    },
    #[error("the quote gives {found:?} where the claim says {claimed}")]
    ValueMismatch { claimed: String, found: Vec<String> },
    #[error("the claim says unit {claimed:?}, the quote gives {found:?}")]
    UnitMismatch { claimed: String, found: String },
    #[error("the quote states an uncertainty that the claim leaves out")]
    UncertaintyDropped,
    #[error("the claim states an uncertainty that the quote does not give")]
    UncertaintyUnsupported,
    #[error("the claim has no {0}")]
    Missing(Part),
    #[error("step {0:?} comes before an earlier step in the quote")]
    StepsOutOfOrder(String),
    #[error("the quote negates this (\"{cue}\") but the claim is affirmed")]
    NegationDropped { cue: String },
    #[error("the claim is negated but the quote has no negation")]
    NegationUnsupported,
    #[error(
        "the quote hedges this (\"{cue}\", {kind:?}) but the claim states it without reservation"
    )]
    HedgeDropped { cue: String, kind: HedgeKind },
    #[error("the claim carries a {0:?} reservation that the quote does not have")]
    HedgeUnsupported(HedgeKind),
}

/// Something the user should see although the claim passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValidationFlag {
    /// A measured value that the quote gives without an uncertainty.
    NoUncertainty,
    /// More than one negation cue: whether they cancel cannot be decided mechanically.
    AmbiguousNegation,
    /// The holder of a position is not named in the quote itself.
    HolderNotInQuote,
}

/// A claim that passed the checks of its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Validated {
    /// A fact for the verifiable types, a position for an assessment or an opinion.
    pub kind: ClaimKind,
    pub flags: Vec<ValidationFlag>,
}
