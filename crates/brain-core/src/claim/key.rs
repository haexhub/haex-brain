//! The comparable form of a claim, used to find a claim that says the same (FR-004). Two claims
//! with equal keys repeat each other; the source and the frame are not part of the key.

use unicode_normalization::UnicodeNormalization;

use super::{Atom, ClaimType, Measure, Position, StructuredValue, Value};
use crate::lang::UnitTable;
use crate::validate::canonical_expression;

/// Significant digits kept when a quantity is compared in coherent SI units, so that exact
/// conversions agree (the same tolerance idea as `UnitTable::same_quantity`).
const SI_DIGITS: usize = 8;

/// Lower case, NFKC and single spaces.
pub(crate) fn fold(text: &str) -> String {
    let folded: String = text.nfkc().collect::<String>().to_lowercase();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn packed(tag: &str, value: &str) -> String {
    format!("{}:{}{}:{}", tag.len(), tag, value.len(), value)
}

fn packed_list(values: impl IntoIterator<Item = String>) -> String {
    values
        .into_iter()
        .map(|value| format!("{}:{}", value.len(), value))
        .collect()
}

fn measure(units: &UnitTable, m: &Measure) -> String {
    let uncertainty = |factor: f64| match m.uncertainty {
        Some(u) => format!("{:.*e}", SI_DIGITS, u * factor),
        None => "-".to_owned(),
    };
    match units.parse(&m.unit) {
        Some(unit) => packed(
            "measure",
            &format!(
                "{:?}|{:.*e}|{}",
                unit.dimension,
                SI_DIGITS,
                unit.to_si(m.value),
                uncertainty(unit.factor)
            ),
        ),
        None => packed(
            "unknown_measure",
            &format!(
                "{}|{:.*e}|{}",
                fold(&m.unit),
                SI_DIGITS,
                m.value,
                uncertainty(1.0)
            ),
        ),
    }
}

pub(crate) fn atom_key(units: &UnitTable, atom: &Atom) -> String {
    match atom {
        Atom::Term(t) => packed("term", &fold(t)),
        Atom::Surface(s) => packed("surface", &fold(s)),
        Atom::Version(v) => packed("version", &fold(v)),
        Atom::Measure(m) => format!("measure:{}", measure(units, m)),
    }
}

pub(crate) fn atoms_key(units: &UnitTable, list: &[Atom]) -> String {
    let mut keys: Vec<String> = list.iter().map(|a| atom_key(units, a)).collect();
    keys.sort();
    keys.dedup();
    packed_list(keys)
}

pub(crate) fn value_key(units: &UnitTable, value: &Value) -> String {
    match value {
        Value::Measure(m) => format!("measure:{}", measure(units, m)),
        Value::Term(t) => packed("term", &fold(t)),
        Value::Text(t) => packed("text", &fold(t)),
        Value::Expression(e) => packed("expression", &canonical_expression(e)),
        Value::Date(d) => packed("date", &format!("{}|{:?}|{:?}", d.year, d.month, d.day)),
        Value::Order { relation, other } => {
            packed("order", &format!("{relation:?}{}", atom_key(units, other)))
        }
        Value::Steps(steps) => packed("steps", &packed_list(steps.iter().map(|s| fold(s)))),
    }
}

fn held_by(position: &Position) -> String {
    packed(
        "holder",
        &format!("{}:{:?}", fold(&position.holder), position.given_on),
    )
}

/// The key of a structured claim of the given type.
pub fn duplicate_key(units: &UnitTable, ty: ClaimType, claim: &StructuredValue) -> String {
    let mut fields = vec![
        packed("type", ty.as_str()),
        packed("subject", &atom_key(units, &claim.subject)),
        packed(
            "property",
            &claim
                .property
                .as_ref()
                .map_or_else(|| "-".to_owned(), |p| atom_key(units, p)),
        ),
        packed("value", &value_key(units, &claim.value)),
        packed("scope", &atoms_key(units, &claim.scope)),
        packed("qualifiers", &atoms_key(units, &claim.qualifiers)),
        packed("polarity", &format!("{:?}", claim.polarity)),
    ];
    let hedges: Vec<&str> = claim.qualification.iter().map(|k| k.as_str()).collect();
    fields.push(packed("hedges", &hedges.join(",")));
    fields.push(packed(
        "bounds",
        &claim
            .bound_qualifiers
            .iter()
            .map(|bound| format!("{bound:?}"))
            .collect::<Vec<_>>()
            .join(","),
    ));
    if let Some(position) = &claim.position {
        fields.push(held_by(position));
    }
    packed_list(fields)
}

/// The key of a free-text claim. The same words held by someone else, or on another date, are
/// another position (FR-054, FR-060).
pub fn free_text_key(ty: ClaimType, text: &str, position: Option<&Position>) -> String {
    let mut fields = vec![packed("type", ty.as_str()), packed("free", &fold(text))];
    fields.extend(position.map(held_by));
    packed_list(fields)
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod key_tests;
