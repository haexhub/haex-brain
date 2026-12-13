//! Timestamps as the TEXT of the schema: ISO-8601 in UTC, `YYYY-MM-DDTHH:MM:SSZ`. The store reads
//! no clock; every time comes from a `ClockPort` or from a value that already carries one.

use brain_core::ports::Timestamp;

#[cfg(test)]
#[path = "time_tests.rs"]
mod time_tests;

const SECONDS_PER_DAY: i64 = 86_400;
/// The year of `i64::MAX` seconds after the epoch; a date beyond it is no timestamp, and the date
/// arithmetic below cannot overflow within it.
const MAX_YEAR: i64 = 292_277_026_596;

/// Days since 1970-01-01 of a civil date (proleptic Gregorian calendar).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The civil date of a day count since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

pub fn to_text(at: Timestamp) -> String {
    let seconds = at.unix_seconds();
    let days = seconds.div_euclid(SECONDS_PER_DAY);
    let in_day = seconds.rem_euclid(SECONDS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        in_day / 3_600,
        in_day % 3_600 / 60,
        in_day % 60
    )
}

fn number(text: &str, from: usize, to: usize) -> Option<i64> {
    let part = text.get(from..to)?;
    part.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| part.parse().ok())
        .flatten()
}

/// Reads exactly the form [`to_text`] writes; anything else is `None`.
pub fn from_text(text: &str) -> Option<Timestamp> {
    let (date, time) = text.split_once('T')?;
    if time.len() != 9
        || time.as_bytes()[2] != b':'
        || time.as_bytes()[5] != b':'
        || time.as_bytes()[8] != b'Z'
    {
        return None;
    }
    let (year_month, day) = date.rsplit_once('-')?;
    let (year, month) = year_month.rsplit_once('-')?;
    let year: i64 = year.parse().ok()?;
    let month: i64 = month.parse().ok()?;
    let day: i64 = day.parse().ok()?;
    let (hour, minute, second) = (
        number(time, 0, 2)?,
        number(time, 3, 5)?,
        number(time, 6, 8)?,
    );
    let valid_date = (-MAX_YEAR..=MAX_YEAR).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && civil_from_days(days_from_civil(year, month, day)) == (year, month, day);
    if !valid_date || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let seconds = i128::from(days_from_civil(year, month, day)) * i128::from(SECONDS_PER_DAY)
        + i128::from(hour * 3_600 + minute * 60 + second);
    let seconds = i64::try_from(seconds).ok()?;
    let timestamp = Timestamp::from_unix_seconds(seconds);
    (to_text(timestamp) == text).then_some(timestamp)
}
