//! A machine-made wording of a claim, in any language (FR-038). Words differ between languages, so
//! only what code can compare is checked: every number with its unit and, for a measured value,
//! negation and reservations.

use super::failure::{Part, ValidationFailure};
use super::modality;
use super::support::{require, Anchors};
use super::view::QuoteView;
use crate::claim::{Atom, StructuredValue, Value};
use crate::lang::Vocabulary;

#[cfg(test)]
#[path = "rendering_tests.rs"]
mod tests;

/// Whether `text` in `language` gives the numbers of `claim` as the claim does.
pub fn check_rendering(
    vocabulary: &Vocabulary,
    claim: &StructuredValue,
    text: &str,
    language: &str,
) -> Result<(), Vec<ValidationFailure>> {
    let view = QuoteView::new(vocabulary, language, text).map_err(|failure| vec![failure])?;
    let mut failures = Vec::new();
    let conditions = [
        (Part::Scope, &claim.scope),
        (Part::Qualifier, &claim.qualifiers),
    ];
    for (part, atoms) in conditions {
        for atom in atoms {
            if matches!(atom, Atom::Measure(_)) {
                failures.extend(require(&view, atom, part).err());
            }
        }
    }
    if let Value::Measure(measure) = &claim.value {
        match require(&view, &Atom::Measure(measure.clone()), Part::Value) {
            Ok(found) => {
                let whole = Anchors {
                    region: 0..view.text.len(),
                    spans: std::iter::once(0..0).collect(),
                    carried: Vec::new(),
                    numeric_value: found.first().cloned(),
                };
                failures.extend(modality::check(&view, claim, &whole).0);
            }
            Err(failure) => failures.push(failure),
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}
