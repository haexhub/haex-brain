//! The comparable form of a claim, used to find a claim that says the same (FR-004). Two claims
//! with equal keys repeat each other; the source and the frame are not part of the key.

use std::fmt::Write as _;

use unicode_normalization::UnicodeNormalization;

use super::{Atom, ClaimType, Measure, StructuredValue, Value};
use crate::lang::UnitTable;

/// Significant digits kept when a quantity is compared in coherent SI units, so that exact
/// conversions agree (the same tolerance idea as `UnitTable::same_quantity`).
const SI_DIGITS: usize = 8;

/// Lower case, NFKC and single spaces.
fn fold(text: &str) -> String {
    let folded: String = text.nfkc().collect::<String>().to_lowercase();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn compact(text: &str) -> String {
    fold(text).split_whitespace().collect()
}

fn measure(units: &UnitTable, m: &Measure) -> String {
    let uncertainty = |factor: f64| match m.uncertainty {
        Some(u) => format!("{:.*e}", SI_DIGITS, u * factor),
        None => "-".to_owned(),
    };
    match units.parse(&m.unit) {
        Some(unit) => format!(
            "{:?}|{:.*e}|{}",
            unit.dimension,
            SI_DIGITS,
            unit.to_si(m.value),
            uncertainty(unit.factor)
        ),
        None => format!(
            "?{}|{:.*e}|{}",
            fold(&m.unit),
            SI_DIGITS,
            m.value,
            uncertainty(1.0)
        ),
    }
}

fn atom(units: &UnitTable, atom: &Atom) -> String {
    match atom {
        Atom::Term(t) => format!("term:{}", fold(t)),
        Atom::Surface(s) => format!("surface:{}", fold(s)),
        Atom::Version(v) => format!("version:{}", fold(v)),
        Atom::Measure(m) => format!("measure:{}", measure(units, m)),
    }
}

fn atoms(units: &UnitTable, list: &[Atom]) -> String {
    let mut keys: Vec<String> = list.iter().map(|a| atom(units, a)).collect();
    keys.sort();
    keys.dedup();
    keys.join(";")
}

fn value(units: &UnitTable, value: &Value) -> String {
    match value {
        Value::Measure(m) => format!("measure:{}", measure(units, m)),
        Value::Term(t) => format!("term:{}", fold(t)),
        Value::Text(t) => format!("text:{}", fold(t)),
        Value::Expression(e) => format!("expression:{}", compact(e)),
        Value::Date(d) => format!("date:{}-{:?}-{:?}", d.year, d.month, d.day),
        Value::Order { relation, other } => {
            format!("order:{relation:?}:{}", atom(units, other))
        }
        Value::Steps(steps) => format!(
            "steps:{}",
            steps.iter().map(|s| fold(s)).collect::<Vec<_>>().join(";")
        ),
    }
}

/// The key of a structured claim of the given type.
pub fn duplicate_key(units: &UnitTable, ty: ClaimType, claim: &StructuredValue) -> String {
    let mut key = format!("{}|{}", ty.as_str(), atom(units, &claim.subject));
    let _ = write!(
        key,
        "|{}",
        claim
            .property
            .as_ref()
            .map_or_else(|| "-".to_owned(), |p| atom(units, p))
    );
    let _ = write!(key, "|{}", value(units, &claim.value));
    let _ = write!(key, "|scope:{}", atoms(units, &claim.scope));
    let _ = write!(key, "|qualifiers:{}", atoms(units, &claim.qualifiers));
    let _ = write!(key, "|{:?}", claim.polarity);
    let hedges: Vec<&str> = claim.qualification.iter().map(|k| k.as_str()).collect();
    let _ = write!(key, "|hedges:{}", hedges.join(","));
    if let Some(position) = &claim.position {
        let _ = write!(
            key,
            "|holder:{}:{:?}",
            fold(&position.holder),
            position.given_on
        );
    }
    key
}

/// The key of a free-text claim.
pub fn free_text_key(ty: ClaimType, text: &str) -> String {
    format!("{}|free:{}", ty.as_str(), fold(text))
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod key_tests;
