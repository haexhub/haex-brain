use super::*;

fn text(input: &str) -> String {
    normalize(input, HyphenMode::Drop).as_str().to_owned()
}

#[test]
fn unicode_is_folded_to_nfkc() {
    assert_eq!(text("\u{fb01}nden"), "finden", "ligature");
    assert_eq!(text("e\u{301}"), "\u{e9}", "combining accent");
    assert_eq!(text("m/s\u{b2}"), "m/s2", "superscript");
    assert_eq!(text("9,81\u{a0}m"), "9,81 m", "no-break space");
    assert_eq!(text("a\u{2009}b"), "a b", "thin space");
}

#[test]
fn whitespace_runs_become_one_space() {
    assert_eq!(text("a  b\n c\t\td\r\ne"), "a b c d e");
    assert_eq!(text("  a  "), " a ");
}

#[test]
fn invisible_hyphenation_marks_vanish() {
    assert_eq!(text("Ge\u{ad}schwindigkeit"), "Geschwindigkeit");
    assert_eq!(text("a\u{200b}b"), "ab");
}

#[test]
fn a_hyphen_at_a_line_end_before_a_lowercase_letter_joins_the_word() {
    assert_eq!(text("Die Ge-\nschwindigkeit"), "Die Geschwindigkeit");
    assert_eq!(text("ve-  \r\n  locity"), "velocity");
}

#[test]
fn a_hyphen_before_a_capital_letter_stays_a_compound_hyphen() {
    assert_eq!(text("Euler-\nVerfahren"), "Euler-Verfahren");
}

#[test]
fn a_hyphen_inside_a_line_is_not_touched() {
    assert_eq!(
        text("closed-form Euler-Verfahren - und"),
        "closed-form Euler-Verfahren - und"
    );
    assert_eq!(text("Energie- und Wärme"), "Energie- und Wärme");
}

#[test]
fn the_keep_mode_reads_a_lowercase_line_end_hyphen_as_a_compound() {
    let kept = normalize("closed-\nform", HyphenMode::Keep);
    assert_eq!(kept.as_str(), "closed-form");
    let dropped = normalize("closed-\nform", HyphenMode::Drop);
    assert_eq!(dropped.as_str(), "closedform");
}

#[test]
fn a_normalised_range_maps_back_to_the_original_bytes() {
    let original = "Wir \u{fb01}nden  keinen Ge-\nschwindigkeit";
    let normalised = normalize(original, HyphenMode::Drop);
    let start = normalised.as_str().find("finden").unwrap();
    let range = normalised
        .original_range(start..start + "finden".len())
        .unwrap();
    assert_eq!(&original[range], "\u{fb01}nden");

    let start = normalised.as_str().find("keinen Geschwindigkeit").unwrap();
    let end = start + "keinen Geschwindigkeit".len();
    let range = normalised.original_range(start..end).unwrap();
    assert_eq!(&original[range], "keinen Ge-\nschwindigkeit");
}

#[test]
fn a_collapsed_space_maps_to_the_whole_run() {
    let original = "a \n\t b";
    let normalised = normalize(original, HyphenMode::Drop);
    assert_eq!(normalised.as_str(), "a b");
    assert_eq!(
        normalised.original_range(1..2).map(|r| &original[r]),
        Some(" \n\t ")
    );
}

#[test]
fn an_empty_or_out_of_range_span_has_no_original() {
    let normalised = normalize("abc", HyphenMode::Drop);
    assert_eq!(normalised.original_range(1..1), None);
    assert_eq!(normalised.original_range(2..9), None);
}

#[test]
fn normalising_normalised_text_changes_nothing() {
    let once = text("Wir \u{fb01}nden  keinen Ge-\nschwindigkeit m/s\u{b2}");
    assert_eq!(text(&once), once);
}

#[test]
fn the_reading_form_keeps_superscripts_and_still_joins_hyphenation() {
    let reading = normalize_for_reading(
        "g = 9,81\u{a0}m/s\u{b2}, Ge-\nschwindigkeit \u{fb01}nden 10\u{207b}\u{b3}",
    );
    assert_eq!(
        reading.as_str(),
        "g = 9,81 m/s\u{b2}, Geschwindigkeit finden 10\u{207b}\u{b3}"
    );
}
