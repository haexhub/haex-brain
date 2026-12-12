use crate::lang::{HedgeKind, Vocabulary};

fn hedges(language: &str, text: &str) -> Vec<(String, HedgeKind)> {
    let vocabulary = Vocabulary::builtin().unwrap();
    vocabulary
        .language(language)
        .unwrap()
        .hedges
        .find(text)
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
