use super::Timestamp;

#[test]
fn timestamp_day_difference_handles_extreme_values_without_overflow() {
    let latest = Timestamp::from_unix_seconds(i64::MAX);
    let earliest = Timestamp::from_unix_seconds(i64::MIN);
    assert_eq!(latest.days_since(earliest), 213_503_982_334_601);
    assert_eq!(earliest.days_since(latest), -213_503_982_334_602);
}

#[test]
fn timestamp_day_difference_rounds_negative_intervals_down() {
    let earlier = Timestamp::from_unix_seconds(0);
    let later = Timestamp::from_unix_seconds(1);
    assert_eq!(earlier.days_since(later), -1);
}
