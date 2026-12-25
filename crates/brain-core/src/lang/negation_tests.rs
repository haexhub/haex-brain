use crate::lang::Vocabulary;

fn cues(language: &str, text: &str) -> Vec<(String, String)> {
    let vocabulary = Vocabulary::builtin().unwrap();
    let data = vocabulary.language(language).unwrap();
    data.negation
        .find(text, &data.sentences)
        .into_iter()
        .map(|cue| {
            (
                text[cue.start..cue.end].to_owned(),
                text[cue.end..cue.scope_end].trim().to_owned(),
            )
        })
        .collect()
}

#[test]
fn german_cues_come_from_the_data() {
    let found = cues(
        "de",
        "Die Bewegungsgleichung ist nicht in geschlossener Form lösbar, sobald",
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "nicht");
}

#[test]
fn english_cues_include_contractions_with_either_apostrophe() {
    assert_eq!(cues("en", "It doesn't conserve energy").len(), 1);
    assert_eq!(cues("en", "It doesn\u{2019}t conserve energy").len(), 1);
    assert_eq!(
        cues("en", "The equation has no closed-form solution").len(),
        1
    );
}

#[test]
fn a_phrase_cue_is_one_cue_and_wins_over_its_words() {
    let found = cues("de", "Das gilt nicht mehr");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "nicht mehr");
    let found = cues("en", "It is no longer valid");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "no longer");
}

#[test]
fn the_scope_covers_the_data_defined_number_of_tokens_after_the_cue() {
    // German: scope_tokens = 5, English: scope_tokens = 4.
    let found = cues("de", "nicht eins zwei drei vier fünf sechs");
    assert_eq!(found[0].1, "eins zwei drei vier fünf");
    let found = cues("en", "not one two three four five");
    assert_eq!(found[0].1, "one two three four");
}

#[test]
fn the_scope_stops_at_the_end_of_the_clause() {
    let found = cues("en", "not here, but there");
    assert_eq!(found[0].1, "here");
}

#[test]
fn an_affirmative_text_has_no_cue_and_a_word_inside_another_word_is_not_a_cue() {
    assert!(cues("en", "The method conserves energy").is_empty());
    assert!(cues("en", "A notable result, nothing").len() == 1);
    assert!(cues("de", "Eine Nichtigkeit").is_empty());
}

#[test]
fn a_cue_without_a_following_token_has_an_empty_scope() {
    let found = cues("de", "gibt es keine");
    assert_eq!(found[0].0, "keine");
    assert_eq!(found[0].1, "");
}

#[test]
fn every_negated_modal_contraction_is_a_cue() {
    for cue in ["mustn't", "needn\u{2019}t", "shan't", "mightn't"] {
        assert_eq!(cues("en", &format!("It {cue} be heated")).len(), 1, "{cue}");
    }
}
