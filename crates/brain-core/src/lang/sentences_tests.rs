use super::{BoundaryKind, SentenceRules};
use crate::error::LangError;
use crate::lang::{LanguageSources, Vocabulary};

fn rules(language: &str) -> SentenceRules {
    Vocabulary::builtin()
        .unwrap()
        .language(language)
        .unwrap()
        .sentences
        .clone()
}

fn sentences<'a>(language: &str, text: &'a str) -> Vec<&'a str> {
    rules(language)
        .sentence_spans(text)
        .into_iter()
        .map(|range| &text[range])
        .collect()
}

fn paragraphs<'a>(language: &str, text: &'a str) -> Vec<&'a str> {
    rules(language)
        .paragraphs(text)
        .into_iter()
        .map(|range| &text[range])
        .collect()
}

#[test]
fn german_abbreviations_end_no_sentence() {
    let text = "Wasser, z. B. Regen, fällt. Dann kommt Dr. Müller mit Prof. Schmidt.";
    assert_eq!(
        sentences("de", text),
        vec![
            "Wasser, z. B. Regen, fällt.",
            "Dann kommt Dr. Müller mit Prof. Schmidt."
        ]
    );
}

#[test]
fn an_abbreviation_matches_without_its_inner_space_across_one_line_break_and_capitalised() {
    let text = "Metalle, z.B. Eisen, leiten. Z. B. Kupfer leitet, d.\nh. Strom fließt.";
    assert_eq!(
        sentences("de", text),
        vec![
            "Metalle, z.B. Eisen, leiten.",
            "Z. B. Kupfer leitet, d.\nh. Strom fließt."
        ]
    );
}

#[test]
fn abbreviation_neighbor_scans_stop_at_the_configured_paragraph_boundary() {
    let text = "z.\nB. Wert";
    let mut german = rules("de");
    german.paragraph_line_breaks = 1;
    assert_eq!(
        german
            .sentence_spans(text)
            .into_iter()
            .map(|range| &text[range])
            .collect::<Vec<_>>(),
        vec!["z.", "B.", "Wert"]
    );

    let german = rules("de");
    assert_eq!(
        german
            .sentence_spans(text)
            .into_iter()
            .map(|range| &text[range])
            .collect::<Vec<_>>(),
        vec![text]
    );
}

#[test]
fn abbreviation_token_search_stops_at_the_token_length_limit() {
    let text = format!("A.{}", "x".repeat(10_000));
    assert!(super::tokens_around(&rules("en"), &text, 1, 1).is_none());
}

#[test]
fn english_abbreviations_end_no_sentence() {
    let text = "Use a solvent, e.g. Water, i.e. H2O. Then ask Dr. Smith.";
    assert_eq!(
        sentences("en", text),
        vec![
            "Use a solvent, e.g. Water, i.e. H2O.",
            "Then ask Dr. Smith."
        ]
    );
}

#[test]
fn an_abbreviation_is_matched_as_a_whole_word_only() {
    // "ca." is an English abbreviation, but not inside "Africa.".
    let text = "It lives in Africa. The rest is unknown.";
    assert_eq!(
        sentences("en", text),
        vec!["It lives in Africa.", "The rest is unknown."]
    );
    // An opening bracket before the abbreviation does not hide it.
    let text = "Metalle (z. B. Eisen) leiten.";
    assert_eq!(sentences("de", text), vec![text]);
}

#[test]
fn decimal_and_grouped_numbers_end_nothing() {
    let text = "Der Wert ist 3,5 m und 1.000 Schritte. Danach 3.5 Prozent.";
    assert_eq!(
        sentences("de", text),
        vec![
            "Der Wert ist 3,5 m und 1.000 Schritte.",
            "Danach 3.5 Prozent."
        ]
    );
    let text = "The value is 3.5 m and 1,000 steps. Then 3,5 units.";
    assert_eq!(
        sentences("en", text),
        vec!["The value is 3.5 m and 1,000 steps.", "Then 3,5 units."]
    );
}

#[test]
fn a_german_ordinal_ends_no_sentence_but_a_final_number_does() {
    let text = "Am 3. Oktober begann im 19. Jahrhundert alles. Das Ergebnis ist 42. Danach nichts.";
    assert_eq!(
        sentences("de", text),
        vec![
            "Am 3. Oktober begann im 19. Jahrhundert alles.",
            "Das Ergebnis ist 42.",
            "Danach nichts."
        ]
    );
}

#[test]
fn closing_quotation_marks_belong_to_the_sentence_they_close() {
    let text = "\u{201e}Die Masse ist 5 kg.\u{201c} Die L\u{e4}nge ist 2 m.";
    assert_eq!(
        sentences("de", text),
        vec![
            "\u{201e}Die Masse ist 5 kg.\u{201c}",
            "Die L\u{e4}nge ist 2 m."
        ]
    );
    let text = "\"Is the mass 5 kg?\" The length is 2 m.";
    assert_eq!(
        sentences("en", text),
        vec!["\"Is the mass 5 kg?\"", "The length is 2 m."]
    );
}

#[test]
fn an_opening_quotation_mark_before_a_capital_letter_starts_a_new_sentence() {
    let text = "Er sagte es. \u{201e}Neu ist das.\u{201c}";
    assert_eq!(
        sentences("de", text),
        vec!["Er sagte es.", "\u{201e}Neu ist das.\u{201c}"]
    );
}

#[test]
fn a_period_before_a_lowercase_word_or_a_number_ends_nothing() {
    let text = "Es sind ca. 4,2 Prozent bzw. etwas mehr.";
    assert_eq!(sentences("de", text), vec![text]);
}

#[test]
fn a_blank_line_ends_a_paragraph_and_a_sentence_without_punctuation() {
    let text = "\u{dc}berschrift\n\nText beginnt hier.\nUnd geht weiter.\n \t\nLetzter";
    assert_eq!(
        paragraphs("de", text),
        vec![
            "\u{dc}berschrift",
            "Text beginnt hier.\nUnd geht weiter.",
            "Letzter"
        ]
    );
    assert_eq!(
        sentences("de", text),
        vec![
            "\u{dc}berschrift",
            "Text beginnt hier.",
            "Und geht weiter.",
            "Letzter"
        ]
    );
}

#[test]
fn several_blank_lines_are_one_paragraph_break_and_empty_text_has_no_paragraph() {
    let text = "\n\nEins\n\n\n\nZwei\n\n";
    assert_eq!(paragraphs("de", text), vec!["Eins", "Zwei"]);
    assert!(paragraphs("de", "").is_empty());
    assert!(paragraphs("de", " \n\n ").is_empty());
    let boundaries = rules("de").boundaries("Eins\n\n\n\nZwei", &[]);
    let breaks: Vec<_> = boundaries
        .iter()
        .filter(|b| b.kind == BoundaryKind::Paragraph)
        .collect();
    assert_eq!(breaks.len(), 1);
}

#[test]
fn spans_are_byte_offsets_on_character_boundaries_of_multibyte_text() {
    let text = "Größe: 5 m… Über Maße. Ende";
    let found = sentences("de", text);
    assert_eq!(found, vec!["Größe: 5 m…", "Über Maße.", "Ende"]);
}

#[test]
fn an_abbreviation_at_the_end_of_the_text_closes_its_sentence() {
    assert_eq!(
        sentences("de", "Äpfel, Birnen usw."),
        vec!["Äpfel, Birnen usw."]
    );
}

#[test]
fn clauses_end_at_a_comma_before_whitespace_only() {
    let text = "Die Masse 0,50 kg, die L\u{e4}nge.";
    let kinds: Vec<BoundaryKind> = rules("de")
        .boundaries(text, &[])
        .into_iter()
        .map(|b| b.kind)
        .collect();
    assert_eq!(kinds, vec![BoundaryKind::Clause, BoundaryKind::Sentence]);
}

const UNITS: &str =
    "dimensions = [\"length\"]\n[[unit]]\nsymbol = \"m\"\ndimension = [1]\nfactor = 1.0\n";
const NUMBERS: &str = "decimal_separator = \".\"\ngroup_separators = [\",\"]\nminus_signs = [\"-\"]\nexponent_markers = [\"e\"]\ntimes_signs = [\"x\"]\n";
const NEGATION: &str = "scope_tokens = 3\nwords = [\"no\"]\nphrases = []\n";
const HEDGE: &str = "[[cue]]\nform = \"maybe\"\nkind = \"epistemic\"\n";
const TERMS: &str = "[[term]]\nid = \"mass\"\ndomain = \"physics\"\nforms = [\"mass\"]\n";

fn language_with(sentences: Option<&str>) -> Result<Vocabulary, LangError> {
    Vocabulary::from_sources(
        UNITS,
        &[LanguageSources {
            code: "xx",
            numbers: Some(NUMBERS),
            negation: Some(NEGATION),
            hedge: Some(HEDGE),
            terms: Some(TERMS),
            sentences,
        }],
    )
}

// A misspelt field name ("closes") and missing fields.
const MISSPELT: &str = "paragraph_line_breaks = 2\nterminators = [\"\u{3002}\"]\ncapital_terminators = []\nclause_separators = [\"\u{3001}\"]\ncloses = []\n";

#[test]
fn a_new_language_needs_only_data() {
    // A language that writes no space between sentences and marks quotations with corner
    // brackets.
    let data = "paragraph_line_breaks = 1\nmarks_need_space = false\nterminators = [\"\u{3002}\"]\ncapital_terminators = []\nclause_separators = [\"\u{3001}\"]\nclosers = [\"\u{300d}\"]\nopening_marks = [\"\u{300c}\"]\nabbreviations = []\nordinal_followers = []\n";
    let vocabulary = language_with(Some(data)).unwrap();
    let rules = &vocabulary.language("xx").unwrap().sentences;
    let text = "\u{300c}\u{4e00}\u{3002}\u{300d}\u{4e8c}\u{3001}\u{4e09}\u{3002}\n\u{56db}";
    let spans: Vec<&str> = rules
        .sentence_spans(text)
        .into_iter()
        .map(|r| &text[r])
        .collect();
    assert_eq!(
        spans,
        vec![
            "\u{300c}\u{4e00}\u{3002}\u{300d}",
            "\u{4e8c}\u{3001}\u{4e09}\u{3002}",
            "\u{56db}"
        ]
    );
    assert_eq!(rules.paragraphs(text).len(), 2);
}

#[test]
fn a_language_without_sentence_data_is_a_typed_error() {
    assert_eq!(
        language_with(None).unwrap_err(),
        LangError::MissingFile {
            language: "xx".into(),
            file: "sentences.toml",
        }
    );
    assert!(matches!(
        language_with(Some(MISSPELT)).unwrap_err(),
        LangError::Parse { .. }
    ));
}

#[test]
fn inconsistent_sentence_data_is_refused() {
    let valid = |overrides: &[(&str, &str)]| {
        let mut fields = vec![
            ("paragraph_line_breaks", "2"),
            ("marks_need_space", "true"),
            ("terminators", "[\"!\"]"),
            ("capital_terminators", "[\".\"]"),
            ("clause_separators", "[\",\"]"),
            ("closers", "[\")\"]"),
            ("opening_marks", "[\"(\"]"),
            ("abbreviations", "[\"Dr.\"]"),
            ("ordinal_followers", "[\"Mai\"]"),
        ];
        for (key, value) in overrides {
            fields.iter_mut().find(|(k, _)| k == key).unwrap().1 = value;
        }
        fields
            .iter()
            .map(|(k, v)| format!("{k} = {v}\n"))
            .collect::<String>()
    };
    assert!(language_with(Some(&valid(&[]))).is_ok());
    for broken in [
        valid(&[("paragraph_line_breaks", "0")]),
        valid(&[("terminators", "[]"), ("capital_terminators", "[]")]),
        valid(&[("clause_separators", "[\"!\"]")]),
        valid(&[("capital_terminators", "[\"!\"]")]),
        valid(&[("closers", "[\" \"]")]),
        valid(&[("abbreviations", "[\"Dr\"]")]),
        valid(&[("abbreviations", "[\" \"]")]),
        valid(&[("ordinal_followers", "[\"zwei Worte\"]")]),
        valid(&[("ordinal_followers", "[\"\"]")]),
    ] {
        assert!(
            matches!(
                language_with(Some(&broken)).unwrap_err(),
                LangError::Invalid { .. }
            ),
            "{broken}"
        );
    }
}

#[test]
fn windows_line_ends_make_paragraph_breaks_too() {
    let text = "Erster Absatz.\r\n\r\nZweiter Absatz.\r\nGleicher Absatz.";
    assert_eq!(
        paragraphs("de", text),
        vec!["Erster Absatz.", "Zweiter Absatz.\r\nGleicher Absatz."]
    );
}

#[test]
fn a_very_long_token_before_a_period_is_not_taken_for_an_abbreviation() {
    // Tokens longer than any abbreviation are not compared at all, and end their sentence.
    let long = "x".repeat(200);
    let text = format!("Wert {long}. Danach mehr.");
    let found = sentences("de", &text);
    assert_eq!(found.len(), 2);
    assert_eq!(found[1], "Danach mehr.");
}

#[test]
fn sentence_rules_of_an_unknown_language_are_a_typed_error() {
    assert_eq!(
        Vocabulary::builtin().unwrap().language("fr").unwrap_err(),
        LangError::UnknownLanguage("fr".into())
    );
}

#[test]
fn a_protected_range_keeps_its_marks_from_ending_a_sentence() {
    let rules = rules("de");
    let text = "Siehe [[A. B]] hier. Dann Ende.";
    let title = text.find("[[").unwrap()..text.find("]]").unwrap() + 2;
    let protected = [title];
    let spans = |protected: &[std::ops::Range<usize>]| -> Vec<&str> {
        rules
            .sentence_spans_around(text, protected)
            .into_iter()
            .map(|range| &text[range])
            .collect()
    };
    assert_eq!(spans(&protected), ["Siehe [[A. B]] hier.", "Dann Ende."]);
    assert!(spans(&[]).len() > 2, "without protection the title is cut");
}
