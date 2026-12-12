//! Software behaviour: the behaviour must be bound to the named software and the named version
//! in the quote (FR-039). A behaviour without a version is not a fact about any version.

use super::failure::{Part, ValidationFailure};
use super::support::{
    check_conditions, describe, mentions, parts, require, sentence_region, within, Anchors,
};
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{Atom, ClaimType, StructuredValue, Value};

#[cfg(test)]
#[path = "software_tests.rs"]
mod software_tests;

pub struct SoftwareBehaviour;

impl Validator for SoftwareBehaviour {
    fn claim_type(&self) -> ClaimType {
        ClaimType::SoftwareBehaviour
    }

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>> {
        let versions: Vec<&Atom> = claim
            .scope
            .iter()
            .filter(|a| matches!(a, Atom::Version(_)))
            .collect();
        let mut failures = Vec::new();
        if claim.property.is_none() {
            failures.push(ValidationFailure::Missing(Part::Property));
        }
        if versions.is_empty() {
            failures.push(ValidationFailure::Missing(Part::Version));
        }
        if !failures.is_empty() {
            return Err(failures);
        }
        let found = parts(view, claim)?;
        let behaviour = match &claim.value {
            Value::Text(text) => mentions(view, &Atom::Surface(text.clone()), Part::Value),
            Value::Term(id) => mentions(view, &Atom::Term(id.clone()), Part::Value),
            _ => {
                return Err(vec![ValidationFailure::WrongShape {
                    ty: ClaimType::SoftwareBehaviour,
                    expected: "a text or a term",
                }])
            }
        }
        .map_err(|f| vec![f])?;
        if behaviour.is_empty() {
            failures.push(ValidationFailure::Unsupported {
                part: Part::Value,
                what: format!("{:?}", claim.value),
            });
        }
        let mut version_spans = Vec::new();
        for version in &versions {
            match require(view, version, Part::Version) {
                Ok(spans) => version_spans.push(spans),
                Err(failure) => failures.push(failure),
            }
        }
        if !failures.is_empty() {
            return Err(failures);
        }
        let property = found.property.clone().unwrap_or_default();
        let bound = behaviour.iter().find_map(|value| {
            let sentence = view.sentence_of(value.start);
            let subject = within(&found.subject, &sentence);
            let property = within(&property, &sentence);
            let versions: Option<Vec<_>> = version_spans
                .iter()
                .map(|spans| within(spans, &sentence).first().cloned())
                .collect();
            let versions = versions?;
            (!subject.is_empty() && !property.is_empty()).then(|| {
                let mut spans = vec![subject[0].clone(), property[0].clone()];
                spans.extend(versions);
                (value.clone(), spans)
            })
        });
        let Some((value, mut spans)) = bound else {
            return Err(vec![ValidationFailure::NotBound {
                part: Part::Version,
                what: versions
                    .iter()
                    .map(|v| describe(v))
                    .collect::<Vec<_>>()
                    .join(", "),
                reason: "software, version and behaviour are not in one sentence",
            }]);
        };
        let sentence = sentence_region(view, std::slice::from_ref(&value));
        let mut conditions = claim.clone();
        conditions.scope.retain(|a| !matches!(a, Atom::Version(_)));
        let mut carried =
            check_conditions(view, &conditions, &sentence, std::slice::from_ref(&value))?;
        spans.push(value.clone());
        carried.push(value);
        Ok(Checked {
            anchors: vec![Anchors {
                region: sentence,
                spans,
                carried,
                numeric_value: None,
            }],
            flags: Vec::new(),
        })
    }
}
