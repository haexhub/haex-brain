use brain_core::ports::Timestamp;

use super::*;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix_seconds(seconds)
}

#[test]
fn the_epoch_and_known_instants_have_their_text() {
    assert_eq!(to_text(at(0)), "1970-01-01T00:00:00Z");
    assert_eq!(to_text(at(1_000_000)), "1970-01-12T13:46:40Z");
    assert_eq!(to_text(at(1_782_950_400)), "2026-07-02T00:00:00Z");
    assert_eq!(to_text(at(-1)), "1969-12-31T23:59:59Z");
}

#[test]
fn leap_days_round_trip() {
    for text in [
        "2024-02-29T12:00:00Z",
        "2000-02-29T00:00:00Z",
        "1900-03-01T00:00:00Z",
        "2100-03-01T23:59:59Z",
        "2026-12-31T23:59:59Z",
    ] {
        let parsed = from_text(text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!(to_text(parsed), text);
    }
}

#[test]
fn every_day_of_a_few_years_round_trips() {
    for seconds in (0..40 * 366 * 86_400).step_by(86_400 / 2 + 13) {
        assert_eq!(from_text(&to_text(at(seconds))), Some(at(seconds)));
    }
}

#[test]
fn text_that_is_not_the_stored_form_is_refused() {
    for text in [
        "",
        "2026-12-12",
        "2026-12-12T00:00:00",
        "2026-12-12 00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-02-30T00:00:00Z",
        "2023-02-29T00:00:00Z",
        "2026-12-12T24:00:00Z",
        "2026-12-12T00:60:00Z",
        "2026-12-12T00:00:00+01:00",
        "+026-12-12T00:00:00Z",
    ] {
        assert_eq!(from_text(text), None, "{text:?}");
    }
}

#[test]
fn every_timestamp_that_is_written_is_read_back_unchanged() {
    for seconds in [
        i64::MIN,
        i64::MIN + 1,
        -62_167_219_201,
        -62_167_219_200,
        -1,
        0,
        253_402_300_799,
        253_402_300_800,
        i64::MAX - 1,
        i64::MAX,
    ] {
        let text = to_text(at(seconds));
        assert_eq!(from_text(&text), Some(at(seconds)), "{seconds} as {text}");
    }
}

#[test]
fn text_beyond_the_range_of_a_timestamp_is_refused_without_a_panic() {
    for text in [
        "99999999999999999-01-01T00:00:00Z",
        "-99999999999999999-01-01T00:00:00Z",
        "292277026597-01-01T00:00:00Z",
        "-292277026597-01-01T00:00:00Z",
        "9223372036854775807-12-31T23:59:59Z",
    ] {
        assert_eq!(from_text(text), None, "{text:?}");
    }
}

#[test]
fn the_first_second_of_year_10000_is_written_in_a_form_that_reads_back() {
    assert_eq!(to_text(at(253_402_300_799)), "9999-12-31T23:59:59Z");
    assert_eq!(to_text(at(253_402_300_800)), "10000-01-01T00:00:00Z");
    assert_eq!(
        from_text("10000-01-01T00:00:00Z"),
        Some(at(253_402_300_800))
    );
}
