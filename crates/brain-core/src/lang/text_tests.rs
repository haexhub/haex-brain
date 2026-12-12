use super::{clause_range, find_forms, sentence_range, words};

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
    );
    let kinds: Vec<usize> = hits.iter().map(|h| h.payload).collect();
    assert_eq!(kinds, vec![1, 2, 0]);
}

#[test]
fn a_form_matches_whole_words_only_and_without_regard_to_case() {
    let forms = [("kraft".to_owned(), ())];
    assert_eq!(find_forms("Die Kraft wirkt", &forms).len(), 1);
    assert_eq!(find_forms("Die KRAFT wirkt", &forms).len(), 1);
    assert!(find_forms("Die Kraftfahrzeuge", &forms).is_empty());
    assert!(find_forms("Die Abkraft", &forms).is_empty());
}

#[test]
fn match_ranges_are_byte_offsets_of_the_original_text() {
    let text = "Größe: Masse";
    let forms = [("masse".to_owned(), ())];
    let hit = &find_forms(text, &forms)[0];
    assert_eq!(&text[hit.start..hit.end], "Masse");
}

#[test]
fn a_clause_ends_at_sentence_punctuation_and_at_a_comma_before_a_space() {
    let text = "Die Masse beträgt 0,50 kg, die Länge 1,00 m. Danach folgt der Rest";
    let at = |needle: &str| {
        let pos = text.find(needle).unwrap();
        let range = clause_range(text, pos);
        &text[range]
    };
    assert_eq!(at("Masse"), "Die Masse beträgt 0,50 kg");
    assert_eq!(at("Länge"), " die Länge 1,00 m");
    assert_eq!(at("Rest"), " Danach folgt der Rest");
}

#[test]
fn a_decimal_mark_and_an_abbreviation_do_not_end_a_clause() {
    let text = "Es sind ca. 4,2 Prozent und 1.000 Schritte";
    assert_eq!(clause_range(text, 0), 0..text.len());
}

#[test]
fn a_blank_line_ends_a_clause() {
    let text = "Erste Zeile\n\nZweite Zeile";
    assert_eq!(&text[clause_range(text, 0)], "Erste Zeile");
}

#[test]
fn a_sentence_does_not_end_at_a_comma() {
    let text = "Die Masse beträgt 0,50 kg, die Länge 1,00 m; danach der Rest. Neu";
    assert_eq!(
        &text[sentence_range(text, 0)],
        "Die Masse beträgt 0,50 kg, die Länge 1,00 m"
    );
    assert_eq!(&text[sentence_range(text, text.len() - 1)], " Neu");
}
