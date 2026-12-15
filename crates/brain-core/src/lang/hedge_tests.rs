use crate::lang::{HedgeKind, Vocabulary};

fn hedges(language: &str, text: &str) -> Vec<(String, HedgeKind)> {
    let vocabulary = Vocabulary::builtin().unwrap();
    let data = vocabulary.language(language).unwrap();
    data.hedges
        .find(text, &data.sentences)
        .into_iter()
        .map(|m| (text[m.start..m.end].to_owned(), m.kind))
        .collect()
}

#[test]
fn hedges_of_every_kind_are_found_in_german() {
    assert_eq!(
        hedges("de", "Das ist vermutlich so"),
        vec![("vermutlich".into(), HedgeKind::Epistemic)]
    );
    assert_eq!(
        hedges("de", "Der Erfinder baute angeblich eine Maschine"),
        vec![("angeblich".into(), HedgeKind::Reported)]
    );
    assert_eq!(
        hedges("de", "um etwa 4,2 Prozent"),
        vec![("etwa".into(), HedgeKind::Approximation)]
    );
    assert_eq!(
        hedges("de", "Das gilt in der Regel"),
        vec![("in der Regel".into(), HedgeKind::Generality)]
    );
}

#[test]
fn hedges_of_every_kind_are_found_in_english() {
    assert_eq!(
        hedges("en", "It allegedly happened"),
        vec![("allegedly".into(), HedgeKind::Reported)]
    );
    assert_eq!(
        hedges("en", "about 4.2 percent"),
        vec![("about".into(), HedgeKind::Approximation)]
    );
    assert_eq!(
        hedges("en", "It is usually so"),
        vec![("usually".into(), HedgeKind::Generality)]
    );
    assert_eq!(
        hedges("en", "It appears to work"),
        vec![("appears to".into(), HedgeKind::Epistemic)]
    );
}

#[test]
fn a_cue_with_a_trailing_period_matches_with_or_without_it() {
    assert_eq!(hedges("de", "ca. 5 kg").len(), 1);
    assert_eq!(hedges("de", "circa 5 kg").len(), 1);
}

#[test]
fn a_plain_statement_has_no_hedge_and_matching_is_per_language() {
    assert!(hedges("en", "The method conserves energy").is_empty());
    assert!(hedges("en", "Das ist vermutlich so").is_empty());
}

#[test]
fn a_longer_phrase_wins_over_a_shorter_cue_inside_it() {
    let found = hedges("de", "Berichten zufolge ist es so");
    assert_eq!(
        found,
        vec![("Berichten zufolge".into(), HedgeKind::Reported)]
    );
}

fn bound_cues(
    language: &str,
    text: &str,
) -> Vec<(String, Option<crate::lang::BoundRelation>, bool)> {
    let vocabulary = Vocabulary::builtin().unwrap();
    let data = vocabulary.language(language).unwrap();
    data.hedges
        .find(text, &data.sentences)
        .into_iter()
        .filter(|m| m.kind == HedgeKind::Bound)
        .map(|m| (text[m.start..m.end].to_owned(), m.bound, m.trailing))
        .collect()
}

#[test]
fn a_bound_cue_keeps_its_comparator_and_whether_it_may_trail_the_number() {
    use crate::lang::BoundRelation::*;
    assert_eq!(
        bound_cues("en", "below 5 kg, above 5 kg, at most 5 kg, at least 5 kg"),
        vec![
            ("below".into(), Some(LessThan), false),
            ("above".into(), Some(GreaterThan), false),
            ("at most".into(), Some(AtMost), true),
            ("at least".into(), Some(AtLeast), true),
        ]
    );
    assert_eq!(
        bound_cues(
            "de",
            "unter 5 kg, über 5 kg, höchstens 5 kg, mindestens 5 kg"
        ),
        vec![
            ("unter".into(), Some(LessThan), false),
            ("über".into(), Some(GreaterThan), false),
            ("höchstens".into(), Some(AtMost), true),
            ("mindestens".into(), Some(AtLeast), true),
        ]
    );
}

#[test]
fn the_noun_claims_is_not_a_reporting_cue_but_the_verb_is() {
    assert!(hedges("en", "The number of claims is 5.").is_empty());
    assert_eq!(
        hedges("en", "The author claims that it works."),
        vec![("claims".into(), HedgeKind::Reported)]
    );
}

#[test]
fn only_a_bound_cue_can_trail_the_number_and_neutral_phrases_must_not_be_blank() {
    let units = include_str!("../../../../data/vocab/units.toml");
    let sources = |hedge: &'static str| crate::lang::LanguageSources {
        code: "en",
        terms: Some(include_str!("../../../../data/vocab/en/terms.toml")),
        hedge: Some(hedge),
        negation: Some(include_str!("../../../../data/vocab/en/negation.toml")),
        numbers: Some(include_str!("../../../../data/vocab/en/numbers.toml")),
        sentences: Some(include_str!("../../../../data/vocab/en/sentences.toml")),
    };
    let broken = "[[cue]]\nform = \"maybe\"\nkind = \"epistemic\"\ntrailing = true\n";
    assert!(Vocabulary::from_sources(units, &[sources(broken)]).is_err());
    let blank = "[[cue]]\nform = \"maybe\"\nkind = \"epistemic\"\n[[neutral]]\nform = \" \"\n";
    assert!(Vocabulary::from_sources(units, &[sources(blank)]).is_err());
    let fine =
        "[[cue]]\nform = \"maybe\"\nkind = \"epistemic\"\n[[neutral]]\nform = \"of maybe\"\n";
    assert!(Vocabulary::from_sources(units, &[sources(fine)]).is_ok());
}
