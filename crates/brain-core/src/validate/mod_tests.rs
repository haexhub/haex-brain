use crate::claim::{ClaimKind, ClaimType, Polarity, StructuredValue, Value};
use crate::error::LangError;
use crate::lang::HedgeKind;
use crate::validate::test_helpers_tests::*;
use crate::validate::*;

const DE_DEFINITION: &str = "Eine Primzahl ist eine natürliche Zahl mit genau zwei Teilern.";

fn definition(polarity: Polarity) -> StructuredValue {
    let mut claim = text_claim(
        term("prime_number"),
        None,
        "natürliche Zahl mit genau zwei Teilern",
    );
    claim.polarity = polarity;
    claim
}

#[test]
fn every_claim_type_has_a_validator_of_its_own() {
    for ty in ClaimType::ALL {
        assert_eq!(validator_for(ty).claim_type(), ty);
    }
}

#[test]
fn a_fact_type_that_passes_is_a_fact_and_a_position_type_is_a_position() {
    let fact = accepted(
        ClaimType::Definition,
        &definition(Polarity::Affirmed),
        DE_DEFINITION,
        "de",
    );
    assert_eq!(fact.kind, ClaimKind::Fact);

    let mut opinion = text_claim(surface("Verfahren"), None, "ist gut geeignet");
    opinion.position = Some(crate::claim::Position {
        holder: "Beispielinstitut".into(),
        given_on: None,
    });
    let result = accepted(
        ClaimType::Opinion,
        &opinion,
        "Das Verfahren ist gut geeignet, meint das Beispielinstitut.",
        "de",
    );
    assert_eq!(result.kind, ClaimKind::Position);
}

#[test]
fn a_value_of_the_wrong_shape_for_the_type_is_refused() {
    let claim = StructuredValue::new(term("prime_number"), None, Value::Measure(measure(2.0, "")));
    let found = failures(ClaimType::Definition, &claim, DE_DEFINITION, "de");
    assert!(
        matches!(found[0], ValidationFailure::WrongShape { .. }),
        "{found:?}"
    );
}

#[test]
fn an_unknown_language_is_a_typed_failure_not_a_default() {
    let found = failures(
        ClaimType::Definition,
        &definition(Polarity::Affirmed),
        DE_DEFINITION,
        "fr",
    );
    assert_eq!(
        found,
        vec![ValidationFailure::Lang(LangError::UnknownLanguage(
            "fr".into()
        ))]
    );
}

#[test]
fn an_unknown_term_id_is_a_failure() {
    let claim = text_claim(term("phlogiston"), None, "natürliche Zahl");
    let found = failures(ClaimType::Definition, &claim, DE_DEFINITION, "de");
    assert_eq!(
        found,
        vec![ValidationFailure::UnknownTerm("phlogiston".into())]
    );
}

#[test]
fn a_blank_surface_phrase_is_a_failure() {
    let claim = text_claim(surface("  "), None, "natürliche Zahl");
    let found = failures(ClaimType::Definition, &claim, DE_DEFINITION, "de");
    assert!(
        matches!(found[0], ValidationFailure::EmptyPhrase(Part::Subject)),
        "{found:?}"
    );
}

// Negation (FR-040)

#[test]
fn a_negation_in_the_quote_cannot_be_dropped_in_german_or_english() {
    let claim = text_claim(
        surface("Bewegungsgleichung"),
        None,
        "in geschlossener Form lösbar",
    );
    let found = failures(
        ClaimType::Definition,
        &claim,
        "Die Bewegungsgleichung ist nicht in geschlossener Form lösbar, sobald der Winkel groß wird.",
        "de",
    );
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { cue }] if cue == "nicht"),
        "{found:?}"
    );

    let claim = text_claim(surface("equation of motion"), None, "closed-form solution");
    let found = failures(
        ClaimType::Definition,
        &claim,
        "The equation of motion has no closed-form solution once the angle becomes large.",
        "en",
    );
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { cue }] if cue == "no"),
        "{found:?}"
    );
}

#[test]
fn a_negated_claim_is_accepted_when_the_quote_negates_it() {
    let mut claim = text_claim(
        surface("Bewegungsgleichung"),
        None,
        "in geschlossener Form lösbar",
    );
    claim.polarity = Polarity::Negated;
    accepted(
        ClaimType::Definition,
        &claim,
        "Die Bewegungsgleichung ist nicht in geschlossener Form lösbar, sobald der Winkel groß wird.",
        "de",
    );
}

#[test]
fn a_negation_the_quote_does_not_have_cannot_be_added() {
    let mut claim = definition(Polarity::Negated);
    claim.polarity = Polarity::Negated;
    let found = failures(ClaimType::Definition, &claim, DE_DEFINITION, "de");
    assert_eq!(found, vec![ValidationFailure::NegationUnsupported]);
}

#[test]
fn a_negation_in_another_clause_does_not_flip_the_claim() {
    let claim = text_claim(
        surface("Verlet-Verfahren"),
        None,
        "schwankt um den Anfangswert",
    );
    accepted(
        ClaimType::Definition,
        &claim,
        "Das Verlet-Verfahren schwankt um den Anfangswert, die Energie driftet nicht.",
        "de",
    );
}

#[test]
fn a_negation_inside_the_quoted_value_is_carried_by_the_value() {
    let claim = text_claim(
        term("prime_number"),
        None,
        "a natural number that has no positive divisors other than 1 and itself",
    );
    accepted(
        ClaimType::Definition,
        &claim,
        "A prime number is a natural number that has no positive divisors other than 1 and itself.",
        "en",
    );
}

#[test]
fn a_negation_inside_a_scope_phrase_belongs_to_the_scope() {
    let mut claim = text_claim(surface("Pendel"), None, "schwingt");
    claim.scope.push(surface("ohne Reibung"));
    accepted(
        ClaimType::Definition,
        &claim,
        "Das Pendel schwingt ohne Reibung.",
        "de",
    );
}

#[test]
fn a_german_trailing_negation_still_reaches_the_subject() {
    let claim = text_claim(surface("unabhängige Messungen"), None, "gibt es");
    let found = failures(
        ClaimType::Definition,
        &claim,
        "Ein Beweis liegt vor, und unabhängige Messungen gibt es keine.",
        "de",
    );
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { .. }]),
        "{found:?}"
    );
}

#[test]
fn several_negation_cues_are_flagged_and_never_read_as_an_affirmation() {
    let quote = "The method is not without problems.";
    let mut negated = text_claim(surface("method"), None, "problems");
    negated.polarity = Polarity::Negated;
    let result = accepted(ClaimType::Definition, &negated, quote, "en");
    assert!(result.flags.contains(&ValidationFlag::AmbiguousNegation));

    let affirmed = text_claim(surface("method"), None, "problems");
    let found = failures(ClaimType::Definition, &affirmed, quote, "en");
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { .. }]),
        "{found:?}"
    );
}

// Hedges (FR-040)

#[test]
fn a_hedge_in_the_quote_cannot_be_stored_as_certain() {
    let claim = text_claim(surface("Erfinder"), None, "eine Maschine gebaut");
    let found = failures(
        ClaimType::Definition,
        &claim,
        "Der Erfinder hat angeblich eine Maschine gebaut.",
        "de",
    );
    assert_eq!(
        found,
        vec![ValidationFailure::HedgeDropped {
            cue: "angeblich".into(),
            kind: HedgeKind::Reported
        }]
    );

    let mut hedged = claim.clone();
    hedged.qualification.insert(HedgeKind::Reported);
    accepted(
        ClaimType::Definition,
        &hedged,
        "Der Erfinder hat angeblich eine Maschine gebaut.",
        "de",
    );
}

#[test]
fn english_hedges_are_found_too() {
    let claim = text_claim(surface("garage"), None, "a machine was built");
    let found = failures(
        ClaimType::Definition,
        &claim,
        "In the garage it probably happened that a machine was built.",
        "en",
    );
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::HedgeDropped {
                kind: HedgeKind::Epistemic,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn a_hedge_the_quote_does_not_have_cannot_be_added() {
    let mut claim = definition(Polarity::Affirmed);
    claim.qualification.insert(HedgeKind::Epistemic);
    let found = failures(ClaimType::Definition, &claim, DE_DEFINITION, "de");
    assert_eq!(
        found,
        vec![ValidationFailure::HedgeUnsupported(HedgeKind::Epistemic)]
    );
}

#[test]
fn a_hedge_in_another_clause_does_not_qualify_the_claim() {
    let claim = text_claim(
        surface("Verlet-Verfahren"),
        None,
        "schwankt um den Anfangswert",
    );
    accepted(
        ClaimType::Definition,
        &claim,
        "Vermutlich ist das so, aber das Verlet-Verfahren schwankt um den Anfangswert.",
        "de",
    );
}

#[test]
fn failures_are_reported_together_when_both_checks_can_run() {
    let claim = text_claim(surface("Erfinder"), None, "Maschine gebaut");
    let found = failures(
        ClaimType::Definition,
        &claim,
        "Der Erfinder hat angeblich keine Maschine gebaut.",
        "de",
    );
    assert_eq!(found.len(), 2, "{found:?}");
}
