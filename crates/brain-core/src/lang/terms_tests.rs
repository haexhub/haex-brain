use crate::lang::Vocabulary;

fn matches(language: &str, text: &str) -> Vec<String> {
    let vocabulary = Vocabulary::builtin().unwrap();
    let data = vocabulary.language(language).unwrap();
    data.terms
        .find_in(text, &data.sentences)
        .into_iter()
        .map(|m| m.id)
        .collect()
}

#[test]
fn one_term_id_is_found_through_the_surface_forms_of_each_language() {
    assert_eq!(
        matches("de", "Die Masse und die Kräfte"),
        vec!["mass", "force"]
    );
    assert_eq!(
        matches("en", "The mass and the forces"),
        vec!["mass", "force"]
    );
}

#[test]
fn a_compound_form_hides_the_plain_term_inside_it() {
    assert_eq!(
        matches("de", "die kinetische Energie"),
        vec!["kinetic_energy"]
    );
    assert_eq!(matches("en", "the kinetic energy"), vec!["kinetic_energy"]);
}

#[test]
fn text_without_a_controlled_term_matches_nothing() {
    assert!(matches("en", "Nothing controlled here").is_empty());
}

#[test]
fn the_text_of_a_match_is_reported_with_its_range() {
    let vocabulary = Vocabulary::builtin().unwrap();
    let data = vocabulary.language("de").unwrap();
    let (table, sentences) = (&data.terms, &data.sentences);
    let text = "Die Gravitationskonstante G";
    let hit = &table.find_in(text, sentences)[0];
    assert_eq!(&text[hit.start..hit.end], "Gravitationskonstante");
    assert!(table.contains(&hit.id, text, sentences));
    assert!(!table.contains("mass", text, sentences));
}

#[test]
fn attribution_and_enumeration_phrases_hide_the_order_word_inside_them() {
    assert_eq!(
        matches("de", "nach Angaben von Beteiligten"),
        vec!["not_an_order"]
    );
    assert_eq!(matches("de", "nach dem Abschluss"), vec!["order_after"]);
    assert_eq!(
        matches("en", "the following: details"),
        vec!["not_an_order"]
    );
    assert_eq!(
        matches("en", "occurred following the end"),
        vec!["order_after"]
    );
}

#[test]
fn a_number_followed_by_a_count_noun_is_found_in_both_languages() {
    assert_eq!(matches("de", "1.000 Schritte"), vec!["count_noun"]);
    assert_eq!(matches("en", "1,000 steps"), vec!["count_noun"]);
}
