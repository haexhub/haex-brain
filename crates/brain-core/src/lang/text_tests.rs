use super::{clause_range, find_forms, sentence_range, words};
use crate::lang::{SentenceRules, Vocabulary};

fn rules(language: &str) -> SentenceRules {
    Vocabulary::builtin()
        .unwrap()
        .language(language)
        .unwrap()
        .sentences
        .clone()
}

#[test]
fn words_are_runs_of_letters_digits_and_inner_apostrophes_or_hyphens() {
    let text = "Doesn't the Event-Loop wait, 0,5 s?";
    let found: Vec<&str> = words(text).iter().map(|w| &text[w.start..w.end]).collect();
    assert_eq!(
        found,
        vec!["Doesn't", "the", "Event-Loop", "wait", "0", "5", "s"]
    );
}

#[test]
fn words_fold_case_and_the_typographic_apostrophe() {
    let folded: Vec<String> = words("Doesn\u{2019}t KRAFT")
        .into_iter()
        .map(|w| w.folded)
        .collect();
    assert_eq!(folded, vec!["doesn't", "kraft"]);
}

#[test]
fn the_longest_form_wins_and_matches_do_not_overlap() {
    let forms = [
        ("energy".to_owned(), 0),
        ("kinetic energy".to_owned(), 1),
        ("conservation of energy".to_owned(), 2),
    ];
    let hits = find_forms(
        "The kinetic energy and the conservation of energy, energy.",
        &forms,
        &rules("en"),
    );
    let kinds: Vec<usize> = hits.iter().map(|h| h.payload).collect();
    assert_eq!(kinds, vec![1, 2, 0]);
}

#[test]
fn a_form_matches_whole_words_only_and_without_regard_to_case() {
    let forms = [("kraft".to_owned(), ())];
    assert_eq!(find_forms("Die Kraft wirkt", &forms, &rules("de")).len(), 1);
    assert_eq!(find_forms("Die KRAFT wirkt", &forms, &rules("de")).len(), 1);
    assert!(find_forms("Die Kraftfahrzeuge", &forms, &rules("de")).is_empty());
    assert!(find_forms("Die Abkraft", &forms, &rules("de")).is_empty());
}

#[test]
fn match_ranges_are_byte_offsets_of_the_original_text() {
    let text = "Größe: Masse";
    let forms = [("masse".to_owned(), ())];
    let hit = &find_forms(text, &forms, &rules("de"))[0];
    assert_eq!(&text[hit.start..hit.end], "Masse");
}

#[test]
fn a_clause_ends_at_sentence_punctuation_and_at_a_comma_before_a_space() {
    let text = "Die Masse beträgt 0,50 kg, die Länge 1,00 m. Danach folgt der Rest";
    let at = |needle: &str| {
        let pos = text.find(needle).unwrap();
        let range = clause_range(text, &rules("de"), pos);
        &text[range]
    };
    assert_eq!(at("Masse"), "Die Masse beträgt 0,50 kg");
    assert_eq!(at("Länge"), " die Länge 1,00 m");
    assert_eq!(at("Rest"), " Danach folgt der Rest");
}

#[test]
fn a_decimal_mark_and_an_abbreviation_do_not_end_a_clause() {
    let text = "Es sind ca. 4,2 Prozent und 1.000 Schritte";
    assert_eq!(clause_range(text, &rules("de"), 0), 0..text.len());
}

#[test]
fn a_blank_line_ends_a_clause() {
    let text = "Erste Zeile\n\nZweite Zeile";
    assert_eq!(&text[clause_range(text, &rules("de"), 0)], "Erste Zeile");
}

#[test]
fn a_sentence_does_not_end_at_a_comma() {
    let text = "Die Masse beträgt 0,50 kg, die Länge 1,00 m; danach der Rest. Neu";
    assert_eq!(
        &text[sentence_range(text, &rules("de"), 0)],
        "Die Masse beträgt 0,50 kg, die Länge 1,00 m"
    );
    assert_eq!(
        &text[sentence_range(text, &rules("de"), text.len() - 1)],
        " Neu"
    );
}

#[test]
fn a_sentence_ends_before_a_closing_quotation_mark() {
    let text = "\"The mass is 5 kg.\" The length is possibly 2 m.";
    let first = text.find("mass").unwrap();
    let second = text.find("length").unwrap();
    assert_ne!(
        clause_range(text, &rules("en"), first),
        clause_range(text, &rules("en"), second)
    );
    assert_ne!(
        sentence_range(text, &rules("en"), first),
        sentence_range(text, &rules("en"), second)
    );
    let text = "\u{201e}Die Masse ist 5 kg.\u{201c} Die Länge ist möglicherweise 2 m.";
    let first = text.find("Masse").unwrap();
    let second = text.find("Länge").unwrap();
    assert_ne!(
        clause_range(text, &rules("de"), first),
        clause_range(text, &rules("de"), second)
    );
}

#[test]
fn a_multiword_form_does_not_match_across_a_sentence_boundary() {
    let forms = [("energy".to_owned(), 0), ("kinetic energy".to_owned(), 1)];
    let text = "The motion is kinetic. Energy is a conserved quantity.";
    let kinds: Vec<usize> = find_forms(text, &forms, &rules("en"))
        .iter()
        .map(|h| h.payload)
        .collect();
    assert_eq!(kinds, vec![0]);
    let forms = [
        ("energie".to_owned(), 0),
        ("kinetische energie".to_owned(), 1),
    ];
    let text = "Die Bewegung ist kinetisch. Energie ist eine Erhaltungsgröße.";
    assert_eq!(find_forms(text, &forms, &rules("de")).len(), 1);
    let text = "Die kinetische Energie, ist erhalten.";
    let kinds: Vec<usize> = find_forms(text, &forms, &rules("de"))
        .iter()
        .map(|h| h.payload)
        .collect();
    assert_eq!(kinds, vec![1], "a comma inside a phrase does not split it");
}

#[test]
fn a_form_does_not_match_when_a_sentence_boundary_is_inside_its_word_span() {
    let mut rules = rules("en");
    rules.marks_need_space = false;
    rules.terminators = vec!['-'];

    assert!(find_forms("foo-bar", &[("foo-bar".to_owned(), ())], &rules).is_empty());
    assert!(find_forms("foo bar-baz", &[("foo bar-baz".to_owned(), ())], &rules).is_empty());
}

#[test]
fn a_question_or_exclamation_mark_before_a_closing_quotation_mark_ends_the_sentence() {
    let text = "\"Is the mass 5 kg?\" The length is 2 m.";
    let first = text.find("mass").unwrap();
    let second = text.find("length").unwrap();
    assert_ne!(
        sentence_range(text, &rules("en"), first),
        sentence_range(text, &rules("en"), second)
    );
    let text = "\u{201e}Ist die Masse 5 kg?\u{201c} Die Länge ist 2 m.";
    let first = text.find("Masse").unwrap();
    let second = text.find("Länge").unwrap();
    assert_ne!(
        sentence_range(text, &rules("de"), first),
        sentence_range(text, &rules("de"), second)
    );
}

#[test]
fn clauses_and_sentences_follow_the_boundaries_of_the_language_data() {
    // The same splitter as the evidence excerpt: an abbreviation of the language ends nothing.
    let text = "Der Wert stammt von Dr. Müller, z. B. aus Messungen. Neu";
    let de = rules("de");
    assert_eq!(
        &text[sentence_range(text, &de, 0)],
        "Der Wert stammt von Dr. Müller, z. B. aus Messungen"
    );
    assert_eq!(
        &text[clause_range(text, &de, 0)],
        "Der Wert stammt von Dr. Müller"
    );
    let text = "Ask Dr. Smith, e.g. Tomorrow. Then";
    assert_eq!(
        &text[sentence_range(text, &rules("en"), 0)],
        "Ask Dr. Smith, e.g. Tomorrow"
    );
}
