//! The structured content of a claim: subject, property, value, scope and qualifiers in a form
//! that does not depend on a language, plus the polarity and qualification that negation and
//! hedging in the quote must be reflected in (FR-039, FR-040). Validators compare it with a
//! quote; nothing here calls a model.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::lang::{BoundRelation, HedgeKind};

/// A number with its unit symbol from `data/vocab/units.toml` (empty: none) and its uncertainty
/// in the same unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    pub value: f64,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub uncertainty: Option<f64>,
}

/// Something a claim is about or is limited by. A `Term` names a controlled term by its
/// language-neutral id; a `Surface` is a phrase in the language of the quote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Atom {
    Term(String),
    Surface(String),
    Measure(Measure),
    Version(String),
}

/// A date as far as the source gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PartialDate {
    pub year: i32,
    #[serde(default)]
    pub month: Option<u8>,
    #[serde(default)]
    pub day: Option<u8>,
}

impl PartialDate {
    /// Whether `finer` agrees with this date on every part this date gives. A year matches a
    /// full date of that year; a full date never matches a different one.
    pub fn is_covered_by(&self, finer: &Self) -> bool {
        self.year == finer.year
            && self.month.is_none_or(|m| finer.month == Some(m))
            && self.day.is_none_or(|d| finer.day == Some(d))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderRelation {
    Before,
    After,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Value {
    Measure(Measure),
    /// A controlled term, by id.
    Term(String),
    /// A statement in the language of the quote.
    Text(String),
    /// A formula or mathematical statement.
    Expression(String),
    Date(PartialDate),
    /// The subject happened before or after `other`.
    Order {
        relation: OrderRelation,
        other: Atom,
    },
    /// Steps of a procedure, in order, in the language of the quote.
    Steps(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Polarity {
    #[default]
    Affirmed,
    Negated,
}

/// Who holds a position and when it was given (FR-054, FR-060).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub holder: String,
    #[serde(default)]
    pub given_on: Option<PartialDate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuredValue {
    pub subject: Atom,
    #[serde(default)]
    pub property: Option<Atom>,
    pub value: Value,
    #[serde(default)]
    pub scope: Vec<Atom>,
    #[serde(default)]
    pub qualifiers: Vec<Atom>,
    #[serde(default)]
    pub polarity: Polarity,
    /// The hedges the claim carries; empty means it is stated without reservation.
    #[serde(default)]
    pub qualification: BTreeSet<HedgeKind>,
    /// The comparison carried by a bound, such as `< 5 kg` or `>= 5 kg`.
    #[serde(default)]
    pub bound_qualifiers: BTreeSet<BoundRelation>,
    #[serde(default)]
    pub position: Option<Position>,
}

impl StructuredValue {
    pub fn new(subject: Atom, property: Option<Atom>, value: Value) -> Self {
        Self {
            subject,
            property,
            value,
            scope: Vec::new(),
            qualifiers: Vec::new(),
            polarity: Polarity::Affirmed,
            qualification: BTreeSet::new(),
            bound_qualifiers: BTreeSet::new(),
            position: None,
        }
    }
}
