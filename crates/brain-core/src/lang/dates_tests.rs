use crate::claim::PartialDate;
use crate::lang::Vocabulary;

fn dates(language: &str, text: &str) -> Vec<(PartialDate, String)> {
    Vocabulary::builtin()
        .unwrap()
        .scan_dates(language, text)
        .unwrap()
        .into_iter()
        .map(|t| (t.date, text[t.start..t.end].to_owned()))
        .collect()
}

fn date(year: i32, month: Option<u8>, day: Option<u8>) -> PartialDate {
    PartialDate { year, month, day }
}

#[test]
fn iso_dates_are_read_in_every_language() {
    assert_eq!(
        dates("en", "released on 2026-03-12."),
        vec![(date(2026, Some(3), Some(12)), "2026-03-12".into())]
    );
    assert_eq!(
        dates("de", "seit 2026-03"),
        vec![(date(2026, Some(3), None), "2026-03".into())]
    );
}

#[test]
fn german_dates_put_the_day_before_the_month_name() {
    assert_eq!(
        dates("de", "Am 12. März 2026 wurde es veröffentlicht"),
        vec![(date(2026, Some(3), Some(12)), "12. März 2026".into())]
    );
    assert_eq!(
        dates("de", "im Mai 2025"),
        vec![(date(2025, Some(5), None), "Mai 2025".into())]
    );
}

#[test]
fn english_dates_accept_both_orders() {
    assert_eq!(
        dates("en", "on March 12, 2026 it shipped"),
        vec![(date(2026, Some(3), Some(12)), "March 12, 2026".into())]
    );
    assert_eq!(
        dates("en", "on 12 March 2026 it shipped"),
        vec![(date(2026, Some(3), Some(12)), "12 March 2026".into())]
    );
    assert_eq!(
        dates("en", "in May 2025"),
        vec![(date(2025, Some(5), None), "May 2025".into())]
    );
}

#[test]
fn a_bare_year_is_a_date_but_a_grouped_number_is_not() {
    assert_eq!(
        dates("en", "back in 1969 they"),
        vec![(date(1969, None, None), "1969".into())]
    );
    assert!(dates("en", "after 1,000 steps").is_empty());
    assert!(dates("de", "nach 1.000 Schritten").is_empty());
    assert!(dates("en", "a value of 12345 here").is_empty());
}

#[test]
fn a_month_without_a_year_is_not_a_date() {
    assert!(dates("de", "am 12. März gab es").is_empty());
}

#[test]
fn impossible_months_and_days_are_not_dates() {
    assert!(dates("en", "2026-13-01").is_empty());
    assert!(dates("en", "2026-02-45").is_empty());
}

#[test]
fn a_date_covers_the_coarser_date_it_agrees_with() {
    let full = date(2026, Some(3), Some(12));
    assert!(date(2026, None, None).is_covered_by(&full));
    assert!(date(2026, Some(3), None).is_covered_by(&full));
    assert!(full.is_covered_by(&full));
    assert!(!date(2026, Some(4), None).is_covered_by(&full));
    assert!(!full.is_covered_by(&date(2026, None, None)));
}

#[test]
fn dates_come_in_text_order() {
    let found = dates("en", "from 2020-01-02 until June 2021 and 2023");
    let years: Vec<i32> = found.iter().map(|(d, _)| d.year).collect();
    assert_eq!(years, vec![2020, 2021, 2023]);
}

#[test]
fn a_number_with_a_unit_is_not_a_bare_year() {
    assert!(dates("en", "The shipment carried 1500 kg of cargo.").is_empty());
    assert!(dates("de", "Die Lieferung wog 1500 kg.").is_empty());
    assert_eq!(
        dates("en", "It landed in 1969."),
        vec![(date(1969, None, None), "1969".into())]
    );
    assert_eq!(
        dates("de", "Gelandet ist es 1969."),
        vec![(date(1969, None, None), "1969".into())]
    );
}

#[test]
fn an_iso_date_after_a_multibyte_character_has_the_span_of_the_date() {
    let text = "\u{2014}2026-03-12";
    let found = Vocabulary::builtin()
        .unwrap()
        .scan_dates("en", text)
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(&text[found[0].start..found[0].end], "2026-03-12");
}

#[test]
fn adjacent_iso_dates_share_their_separator() {
    assert_eq!(
        dates("en", "from 2020-01 2021-02"),
        vec![
            (date(2020, Some(1), None), "2020-01".into()),
            (date(2021, Some(2), None), "2021-02".into())
        ]
    );
    assert_eq!(dates("de", "2020-01 2021-02").len(), 2);
}

#[test]
fn a_day_that_the_month_does_not_have_is_no_date() {
    let dated =
        |lang: &str, text: &str| dates(lang, text).into_iter().any(|(d, _)| d.day.is_some());
    assert!(!dated("en", "on 2026-02-31"));
    assert!(!dated("en", "on 31 February 2026"));
    assert!(!dated("en", "on February 31, 2026"));
    assert!(!dated("de", "am 31. Februar 2026"));
    assert!(!dated("en", "on 2026-04-31"));
    assert!(!dated("en", "on 2026-02-29"), "2026 is no leap year");
    assert!(dated("en", "on 2024-02-29"));
    assert!(dated("de", "am 29. Februar 2024"));
    assert!(dated("en", "on 2026-01-31"));
}

#[test]
fn english_ordinal_days_are_read() {
    let day = date(2020, Some(3), Some(3));
    for text in [
        "March 3rd, 2020",
        "3rd March 2020",
        "3rd of March 2020",
        "3 of March 2020",
    ] {
        let found = dates("en", &format!("on the {text} it shipped"));
        assert_eq!(found, vec![(day, text.to_owned())]);
    }
    assert_eq!(
        dates("en", "the end of March 2020"),
        vec![(date(2020, Some(3), None), "March 2020".into())]
    );
}

#[test]
fn the_austrian_name_of_january_is_read() {
    assert_eq!(
        dates("de", "am 5. Jänner 2024"),
        vec![(date(2024, Some(1), Some(5)), "5. Jänner 2024".into())]
    );
}
