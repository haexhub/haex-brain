use crate::lang::{Quantity, UnitTable, Vocabulary};

fn scan(language: &str, text: &str) -> Vec<Quantity> {
    Vocabulary::builtin()
        .unwrap()
        .scan_quantities(language, text)
        .unwrap()
}

#[test]
fn a_number_takes_the_unit_that_follows_it() {
    let found = scan(
        "de",
        "Die Schrittweite beträgt 0,01 s, die Simulation umfasst 1.000 Schritte.",
    );
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].value, 0.01);
    assert_eq!(found[0].unit_text.as_deref(), Some("s"));
    assert_eq!(found[1].value, 1000.0);
    assert_eq!(found[1].unit_text, None, "Schritte is a word, not a unit");
}

#[test]
fn a_count_noun_inside_a_compound_token_does_not_hide_an_unknown_unit() {
    for (language, text, expected) in [
        ("en", "The rate is 12 steps/s.", "steps/s"),
        ("de", "Die Rate beträgt 12 Schritte/s.", "Schritte/s"),
    ] {
        let found = scan(language, text);
        assert_eq!(found[0].unknown_unit_text.as_deref(), Some(expected));
    }
}

#[test]
fn units_are_found_in_german_and_english_alike() {
    let de = scan("de", "g = 9,81\u{a0}m/s² und l = 1,00 m.");
    assert_eq!(de[0].value, 9.81);
    assert_eq!(de[0].unit_text.as_deref(), Some("m/s²"));
    assert_eq!(de[1].unit_text.as_deref(), Some("m"));
    let en = scan("en", "g = 9.81 m/s², l = 1.00 m");
    assert_eq!(en[0].value, 9.81);
    assert_eq!(en[0].unit_text.as_deref(), Some("m/s²"));
    assert_eq!(en[1].unit_text.as_deref(), Some("m"));
}

#[test]
fn an_uncertainty_belongs_to_the_value_it_follows() {
    let found = scan("en", "m = 1.50 ± 0.02 kg");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].value, 1.5);
    assert_eq!(found[0].uncertainty, Some(0.02));
    assert_eq!(found[0].unit_text.as_deref(), Some("kg"));
    let found = scan("de", "m = 1,50 +/- 0,02 kg");
    assert_eq!(found[0].uncertainty, Some(0.02));
}

#[test]
fn a_percentage_word_is_a_unit() {
    let found = scan("de", "um etwa 4,2 Prozent vom Startwert");
    assert_eq!(found[0].unit_text.as_deref(), Some("Prozent"));
    let found = scan("en", "by about 4.2 percent from");
    assert_eq!(found[0].unit_text.as_deref(), Some("percent"));
}

#[test]
fn trailing_punctuation_is_not_part_of_the_unit() {
    let found = scan("en", "a period of 2.02 s.");
    assert_eq!(found[0].unit_text.as_deref(), Some("s"));
    let found = scan("en", "(about 5 kg), then");
    assert_eq!(found[0].unit_text.as_deref(), Some("kg"));
}

#[test]
fn byte_ranges_cover_the_number_and_its_unit() {
    let text = "Mean: 40.37 s, which";
    let found = scan("en", text);
    assert_eq!(&text[found[0].start..found[0].end], "40.37 s");
}

#[test]
fn an_unknown_language_is_an_error() {
    let vocabulary = Vocabulary::builtin().unwrap();
    assert!(vocabulary.scan_quantities("fr", "1 m").is_err());
}

#[test]
fn a_scanned_quantity_converts_through_the_unit_table() {
    let vocabulary = Vocabulary::builtin().unwrap();
    let found = vocabulary.scan_quantities("en", "1,000 m").unwrap();
    let unit = vocabulary
        .units()
        .parse(found[0].unit_text.as_deref().unwrap())
        .unwrap();
    let km = vocabulary.units().parse("km").unwrap();
    assert!(UnitTable::same_quantity(found[0].value, &unit, 1.0, &km));
}

#[test]
fn a_spaced_compound_unit_is_read_as_a_whole() {
    let found = scan("en", "force = 5 kg m/s²");
    assert_eq!(found[0].unit_text.as_deref(), Some("kg m/s²"));
    let found = scan("de", "Kraft = 5 kg m/s²");
    assert_eq!(found[0].unit_text.as_deref(), Some("kg m/s²"));
    let found = scan("en", "force = 5 kg·m/s²");
    assert_eq!(found[0].unit_text.as_deref(), Some("kg·m/s²"));
    let found = scan("en", "c = 4.2 J/(kg K) at 20 °C");
    assert_eq!(found[0].unit_text.as_deref(), Some("J/(kg K)"));
}

#[test]
fn prose_after_a_unit_is_not_part_of_it() {
    let found = scan("en", "The block of 5 kg is heavy.");
    assert_eq!(found[0].unit_text.as_deref(), Some("kg"));
    let found = scan("de", "Der Block mit 5 kg ist schwer.");
    assert_eq!(found[0].unit_text.as_deref(), Some("kg"));
}

#[test]
fn a_square_bracket_around_a_quantity_is_not_part_of_its_unit() {
    let found = scan("en", "length = [5 m]");
    assert_eq!(found[0].unit_text.as_deref(), Some("m"));
    let found = scan("de", "Länge = [5 m]");
    assert_eq!(found[0].unit_text.as_deref(), Some("m"));
    let found = scan("en", "(5 m)");
    assert_eq!(found[0].unit_text.as_deref(), Some("m"));
}

#[test]
fn an_unknown_unit_is_kept_apart_from_no_unit() {
    let found = scan("en", "The distance is 0.5 furlong.");
    assert_eq!(found[0].unit_text, None);
    assert_eq!(found[0].unknown_unit_text.as_deref(), Some("furlong"));
    let found = scan("de", "Die Strecke ist 0,5 Furlong lang.");
    assert_eq!(found[0].unknown_unit_text.as_deref(), Some("Furlong"));
    let found = scan("en", "There are 12 steps.");
    assert_eq!(found[0].unit_text, None);
    assert_eq!(found[0].unknown_unit_text, None);
}

#[test]
fn a_deeply_nested_unit_in_a_quote_does_not_crash_the_scan() {
    let depth = 200_000;
    let text = format!("1 {}m{}", "(".repeat(depth), ")".repeat(depth));
    let found = scan("en", &text);
    assert_eq!(found[0].unit_text, None);
}

#[test]
fn a_word_that_is_also_a_unit_symbol_is_a_unit_only_at_the_end() {
    let unit = |language, text: &str| scan(language, text)[0].unit_text.clone();
    assert_eq!(unit("en", "It rose by 5 in 2019."), None);
    assert_eq!(scan("en", "5 in 2019")[0].unknown_unit_text, None);
    assert_eq!(unit("en", "It fell 5 m in 2 s.").as_deref(), Some("m"));
    assert_eq!(unit("en", "The screw is 5 in.").as_deref(), Some("in"));
    assert_eq!(unit("de", "Es begann mit 5 um Mitternacht."), None);
    assert_eq!(unit("de", "Es waren 5 in der Reihe."), None);
}

#[test]
fn an_uncertainty_after_the_unit_belongs_to_the_value_too() {
    for text in ["m = 1.50 kg ± 0.02 kg", "m = 1.50 kg ± 0.02, measured"] {
        let found = scan("en", text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(found[0].uncertainty, Some(0.02), "{text}");
        assert_eq!(found[0].unit_text.as_deref(), Some("kg"), "{text}");
    }
    let found = scan("en", "m = 1.50 kg ± 20 g");
    assert_eq!(found[0].uncertainty, None, "20 is not in kg");
}

#[test]
fn a_long_text_without_punctuation_is_scanned_quickly() {
    // Without a bound on the unit this takes a minute.
    let text = "1 kg m ".repeat(5_000);
    assert_eq!(scan("en", &text).len(), 5_000);
}

#[test]
fn an_uncertainty_in_an_unknown_unit_is_not_one_in_the_unit_of_the_value() {
    let found = scan("en", "The mass is 1.50 kg ± 20 oz.");
    assert_eq!(found[0].uncertainty, None);
    assert_eq!(found[1].unknown_unit_text.as_deref(), Some("oz"));
    for text in [
        "1.50 kg ± 0.02.",
        "1.50 kg ± 0.02 kg",
        "1.50 kg ± 0.02, dry",
        "1.50 kg ± 0.02 at sea level",
        "1.50 kg ± 0.02 in air",
    ] {
        assert_eq!(scan("en", text)[0].uncertainty, Some(0.02), "{text}");
    }
    for text in [
        "1,50 kg ± 0,02 bei Raumtemperatur",
        "1,50 kg ± 0,02 im Vakuum",
    ] {
        assert_eq!(scan("de", text)[0].uncertainty, Some(0.02), "{text}");
    }
}

#[test]
fn a_word_that_is_also_a_unit_symbol_starts_a_spaced_compound_unit() {
    for text in ["5 in / s", "5 in * s", "5 in/s"] {
        let unit = scan("en", text)[0].unit_text.clone();
        assert!(unit.is_some_and(|unit| unit.ends_with('s')), "{text}");
    }
    assert_eq!(scan("en", "5 in 2019")[0].unit_text, None);
}

#[test]
fn a_unit_symbol_that_is_also_a_word_is_the_unit_before_words_of_size() {
    for (language, text, expected) in [
        ("en", "The pipe is 5 in long.", "in"),
        ("en", "a 12 in (30 cm) ruler", "in"),
        ("en", "a sheet of 8 in x 10 in", "in"),
        ("en", "a sheet of 8 in × 10 in", "in"),
        ("de", "Die Schicht ist 5 um dick.", "um"),
    ] {
        let found = scan(language, text)[0].unit_text.clone();
        assert_eq!(found.as_deref(), Some(expected), "{text}");
    }
}
