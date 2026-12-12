use crate::claim::{Atom, ClaimType, Polarity, StructuredValue};
use crate::validate::test_helpers_tests::*;
use crate::validate::{Part, Validated, ValidationFailure};

const QUOTE: &str = "In Node.js 18.2.0 the function Array.prototype.sort is stable.";

fn behaviour(version: Option<&str>) -> StructuredValue {
    let mut claim = text_claim(
        surface("Node.js"),
        Some(surface("Array.prototype.sort")),
        "stable",
    );
    if let Some(version) = version {
        claim.scope.push(Atom::Version(version.into()));
    }
    claim
}

fn run(claim: &StructuredValue, quote: &str) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::SoftwareBehaviour, claim, quote, "en")
}

#[test]
fn a_behaviour_is_bound_to_the_named_software_and_version() {
    run(&behaviour(Some("18.2.0")), QUOTE).unwrap();
}

#[test]
fn a_behaviour_without_a_version_is_refused() {
    let found = run(&behaviour(None), QUOTE).unwrap_err();
    assert_eq!(found, vec![ValidationFailure::Missing(Part::Version)]);
}

#[test]
fn another_version_is_not_supported() {
    for version in ["18.3.0", "18.2", "8.2.0", "18.2.0.1"] {
        let found = run(&behaviour(Some(version)), QUOTE).unwrap_err();
        assert!(
            matches!(
                &found[..],
                [ValidationFailure::Unsupported {
                    part: Part::Version,
                    ..
                }]
            ),
            "{version}: {found:?}"
        );
    }
}

#[test]
fn a_version_at_the_end_of_a_sentence_is_still_found() {
    let quote = "Array.prototype.sort is stable in Node.js 20.1.0.";
    run(&behaviour(Some("20.1.0")), quote).unwrap();
}

#[test]
fn software_version_and_behaviour_must_share_a_sentence() {
    let quote = "The change landed in Node.js 20.1.0. Array.prototype.sort is stable.";
    let found = run(&behaviour(Some("20.1.0")), quote).unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::NotBound { .. }]),
        "{found:?}"
    );
}

#[test]
fn the_software_and_the_behaviour_must_be_in_the_quote() {
    let mut claim = behaviour(Some("18.2.0"));
    claim.subject = surface("Deno");
    let found = run(&claim, QUOTE).unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Subject,
                ..
            }]
        ),
        "{found:?}"
    );
    let mut claim = behaviour(Some("18.2.0"));
    claim.value = crate::claim::Value::Text("fast".into());
    let found = run(&claim, QUOTE).unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Value,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn a_denied_behaviour_needs_a_negated_claim() {
    let quote = "In Node.js 18.2.0 the function Array.prototype.sort is not stable.";
    let found = run(&behaviour(Some("18.2.0")), quote).unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { .. }]),
        "{found:?}"
    );
    let mut negated = behaviour(Some("18.2.0"));
    negated.polarity = Polarity::Negated;
    run(&negated, quote).unwrap();
}

#[test]
fn a_vulnerability_identifier_in_the_value_is_matched_literally() {
    let quote = "Node.js 18.2.0 is affected by CVE-2024-1234 in the function http.request.";
    let mut claim = text_claim(
        surface("Node.js"),
        Some(surface("http.request")),
        "CVE-2024-1234",
    );
    claim.scope.push(Atom::Version("18.2.0".into()));
    run(&claim, quote).unwrap();
    claim.value = crate::claim::Value::Text("CVE-2024-9999".into());
    assert!(run(&claim, quote).is_err());
}

#[test]
fn a_behaviour_is_bound_to_the_version_of_its_own_clause() {
    let quote = "In Node.js 18.2.0 Array.prototype.sort is unstable, but in Node.js 20.1.0 Array.prototype.sort is stable.";
    assert!(run(&behaviour(Some("18.2.0")), quote).is_err());
    run(&behaviour(Some("20.1.0")), quote).unwrap();
    let de = "In Node.js 18.2.0 ist Array.prototype.sort instabil, aber in Node.js 20.1.0 ist Array.prototype.sort stable.";
    assert!(crate::validate::test_helpers_tests::run(
        ClaimType::SoftwareBehaviour,
        &behaviour(Some("18.2.0")),
        de,
        "de"
    )
    .is_err());
    crate::validate::test_helpers_tests::run(
        ClaimType::SoftwareBehaviour,
        &behaviour(Some("20.1.0")),
        de,
        "de",
    )
    .unwrap();
}

#[test]
fn a_version_is_not_the_tail_of_a_longer_version() {
    assert!(run(&behaviour(Some("2.0")), QUOTE).is_err());
    assert!(run(&behaviour(Some("18.2")), QUOTE).is_err());
    assert!(run(&behaviour(Some("8.2.0")), QUOTE).is_err());
    run(
        &behaviour(Some("2.0")),
        "In Node.js 2.0 the function Array.prototype.sort is stable.",
    )
    .unwrap();
    run(
        &behaviour(Some("18.2.0")),
        "The function Array.prototype.sort is stable in Node.js 18.2.0.",
    )
    .unwrap();
    run(
        &behaviour(Some("18.2.0")),
        "Array.prototype.sort is stable in Node.js (18.2.0).",
    )
    .unwrap();
}
