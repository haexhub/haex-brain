use crate::lang::Vocabulary;

fn format(code: &str) -> crate::lang::NumberFormat {
    Vocabulary::builtin()
        .unwrap()
        .language(code)
        .unwrap()
        .numbers
        .clone()
}

fn values(code: &str, text: &str) -> Vec<f64> {
    format(code).scan(text).iter().map(|t| t.value).collect()
}

#[test]
fn german_notation_has_a_decimal_comma_and_grouping_periods() {
    let de = format("de");
    assert_eq!(de.parse("0,01"), Some(0.01));
    assert_eq!(de.parse("1.000"), Some(1000.0));
    assert_eq!(de.parse("1.234,5"), Some(1234.5));
    assert_eq!(de.parse("9,81"), Some(9.81));
    assert_eq!(de.parse("-3,5"), Some(-3.5));
    assert_eq!(de.parse("\u{2212}3,5"), Some(-3.5));
}

#[test]
fn english_notation_has_a_decimal_point_and_grouping_commas() {
    let en = format("en");
    assert_eq!(en.parse("0.01"), Some(0.01));
    assert_eq!(en.parse("1,000"), Some(1000.0));
    assert_eq!(en.parse("1,234.5"), Some(1234.5));
    assert_eq!(en.parse("9.81"), Some(9.81));
}

#[test]
fn the_same_text_means_different_numbers_in_the_two_languages() {
    assert_eq!(format("de").parse("1.234"), Some(1234.0));
    assert_eq!(format("en").parse("1.234"), Some(1.234));
    assert_eq!(format("de").parse("1,234"), Some(1.234));
    assert_eq!(format("en").parse("1,234"), Some(1234.0));
}

#[test]
fn a_separator_that_is_not_a_group_or_decimal_mark_is_not_part_of_the_number() {
    // German "1.5" has a period that groups only before exactly three digits.
    assert_eq!(values("de", "Abschnitt 1.5 zeigt"), vec![1.0, 5.0]);
    assert_eq!(format("de").parse("1.5"), None);
    assert_eq!(format("en").parse("1,5"), None);
    assert_eq!(format("en").parse("12,34,567"), None);
}

#[test]
fn exponents_are_read_in_every_common_spelling() {
    let en = format("en");
    assert_eq!(en.parse("1.5e3"), Some(1500.0));
    assert_eq!(en.parse("2E-3"), Some(0.002));
    assert_eq!(en.parse("1.5 \u{d7} 10^3"), Some(1500.0));
    assert_eq!(en.parse("6.674 x 10^-11"), Some(6.674e-11));
    assert_eq!(en.parse("3 \u{d7} 10\u{2078}"), Some(3e8));
    assert_eq!(en.parse("1 \u{d7} 10\u{207b}\u{b3}"), Some(0.001));
    assert_eq!(format("de").parse("1,5e3"), Some(1500.0));
    assert_eq!(format("de").parse("6,674 \u{d7} 10^-11"), Some(6.674e-11));
}

#[test]
fn a_times_sign_without_a_power_of_ten_is_not_an_exponent() {
    assert_eq!(values("en", "3 x 10 m"), vec![3.0, 10.0]);
}

#[test]
fn scan_finds_every_number_with_its_byte_range() {
    let text = "Die Schrittweite beträgt 0,01 s, die Simulation umfasst 1.000 Schritte.";
    let tokens = format("de").scan(text);
    let found: Vec<(&str, f64)> = tokens
        .iter()
        .map(|t| (&text[t.start..t.end], t.value))
        .collect();
    assert_eq!(found, vec![("0,01", 0.01), ("1.000", 1000.0)]);
}

#[test]
fn a_sign_belongs_to_a_number_only_where_it_cannot_be_a_hyphen() {
    assert_eq!(values("en", "a value of -5 m"), vec![-5.0]);
    assert_eq!(values("en", "pages 5-10"), vec![5.0, 10.0]);
    assert_eq!(values("en", "(-2.5)"), vec![-2.5]);
}

#[test]
fn spaces_group_thousands_only_in_blocks_of_three() {
    assert_eq!(values("de", "12\u{a0}345 Schritte"), vec![12345.0]);
    assert_eq!(values("en", "year 2026 100"), vec![2026.0, 100.0]);
    assert_eq!(values("de", "1 000 und 20 30"), vec![1000.0, 20.0, 30.0]);
}

#[test]
fn a_sentence_period_is_not_a_decimal_point() {
    assert_eq!(values("en", "It took 5. Then 7 more."), vec![5.0, 7.0]);
    assert_eq!(values("de", "Es dauerte 5. Dann 7 mehr."), vec![5.0, 7.0]);
}

#[test]
fn parse_needs_the_whole_text_to_be_one_number() {
    let en = format("en");
    assert_eq!(en.parse("12 apples"), None);
    assert_eq!(en.parse(""), None);
    assert_eq!(en.parse("  7 "), Some(7.0));
}

#[test]
fn a_mantissa_may_start_with_the_decimal_separator() {
    let en = format("en");
    assert_eq!(en.parse(".5"), Some(0.5));
    assert_eq!(en.parse("-.5"), Some(-0.5));
    let de = format("de");
    assert_eq!(de.parse(",5"), Some(0.5));
    assert_eq!(de.parse("-,5"), Some(-0.5));
    let found = en.scan("length = -.5 m");
    assert_eq!(found.len(), 1, "the fraction is not a second number");
    assert_eq!(found[0].value, -0.5);
    assert_eq!(&"length = -.5 m"[found[0].start..found[0].end], "-.5");
    assert_eq!(values("de", "Länge = -,5 m"), vec![-0.5]);
}

#[test]
fn a_range_hyphen_is_not_a_sign() {
    assert_eq!(values("en", "3-5 steps"), vec![3.0, 5.0]);
    assert_eq!(values("en", "3-.5"), vec![3.0, 0.5]);
}

#[test]
fn a_number_beyond_the_float_range_is_no_number() {
    assert!(values("en", "The mass is 1e400 kg.").is_empty());
    assert_eq!(format("en").parse("1e400"), None);
    assert!(values("de", "Die Masse ist 1e400 kg.").is_empty());
    assert_eq!(values("en", "1e300"), vec![1e300]);
}

#[test]
fn an_en_dash_before_a_number_is_a_minus_and_between_numbers_a_range() {
    for language in ["de", "en"] {
        assert_eq!(values(language, "T = \u{2013}5 K"), vec![-5.0]);
        assert_eq!(values(language, "3\u{2013}5 m"), vec![3.0, 5.0]);
        assert_eq!(values(language, "3 \u{2013} 5 m"), vec![3.0, 5.0]);
    }
}

#[test]
fn a_power_of_ten_is_read_with_its_exponent() {
    assert_eq!(values("en", "10\u{b3} kg"), vec![1000.0]);
    assert_eq!(values("en", "10\u{207b}\u{b2} kg"), vec![0.01]);
    assert_eq!(values("en", "-10^3 kg"), vec![-1000.0]);
}

#[test]
fn a_number_is_never_cut_before_its_power_or_fraction() {
    for text in [
        "5\u{b2}",
        "2\u{bd} kg",
        "2 \u{bd} kg",
        "1\u{2044}2",
        "\u{bd}",
    ] {
        assert_eq!(values("en", text), Vec::<f64>::new(), "{text}");
    }
    assert_eq!(values("en", "5 m\u{b2}"), vec![5.0], "the unit's power");
}

#[test]
fn a_range_dash_with_a_space_on_one_side_is_not_a_sign() {
    for code in ["de", "en"] {
        for text in ["3 –5", "3– 5", "3 – 5", "3–5"] {
            assert_eq!(values(code, text), [3.0, 5.0], "{code}: {text}");
        }
        assert_eq!(values(code, "T = –5 K"), [-5.0], "{code}");
        assert_eq!(values(code, "3 -5"), [3.0, -5.0], "{code}");
    }
}
