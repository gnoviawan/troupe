use chrono::FixedOffset;

use super::*;

/// 2023-11-14T22:13:20Z.
const AT: f64 = 1_700_000_000_000.0;

fn zone(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("a valid offset")
}

#[test]
fn recents_times_print_the_local_clock_not_utc() {
    // UTC+7 is already the next morning; UTC-8 is the same afternoon.
    assert_eq!(clock_time_in(AT, &zone(7)), "5:13 AM");
    assert_eq!(clock_time_in(AT, &zone(-8)), "2:13 PM");
    assert_eq!(clock_time_in(AT, &zone(0)), "10:13 PM");
}

#[test]
fn recents_days_start_at_local_midnight() {
    // 2023-11-15T00:00+07:00 is 2023-11-14T17:00Z.
    assert_eq!(day_start_in(AT, &zone(7)), 1_699_981_200_000.0);
    // 2023-11-14T00:00-08:00 is 2023-11-14T08:00Z.
    assert_eq!(day_start_in(AT, &zone(-8)), 1_699_948_800_000.0);
    assert_eq!(day_start_in(AT, &zone(0)), 1_699_920_000_000.0);
}

#[test]
fn recents_dates_use_the_local_calendar_day() {
    let now = AT + 86_400_000.0;
    assert_eq!(short_date_in(AT, now, &zone(7)), "Nov 15");
    assert_eq!(short_date_in(AT, now, &zone(0)), "Nov 14");
    // 2023-12-31T20:00Z is already 2024 at UTC+7, so a 2024 "now" drops the year there only.
    let new_year = 1_704_052_800_000.0;
    let next_day = new_year + 86_400_000.0;
    assert_eq!(short_date_in(new_year, next_day, &zone(7)), "Jan 1");
    assert_eq!(short_date_in(new_year, next_day, &zone(0)), "Dec 31, 2023");
}

#[test]
fn a_commit_date_prints_the_local_date_and_a_two_digit_clock() {
    // 2023-11-14T22:13:20Z: the next morning at UTC+7, the same afternoon at UTC-8.
    assert_eq!(long_datetime_styled_in(AT, &zone(7), DateStyle::EN_US), "Nov 15, 2023, 05:13 AM");
    assert_eq!(long_datetime_styled_in(AT, &zone(-8), DateStyle::EN_US), "Nov 14, 2023, 02:13 PM");
    assert_eq!(long_datetime_styled_in(AT, &zone(0), DateStyle::EN_US), "Nov 14, 2023, 10:13 PM");
}

#[test]
fn a_commit_date_follows_the_systems_date_order_and_clock() {
    // `toLocaleString` in these locales, as Electron prints it: day first and a 24-hour clock
    // outside the US, year first where CLDR puts the year first, month first in the US.
    assert_eq!(long_datetime_styled_in(AT, &zone(0), DateStyle::for_locale("de-DE")), "14 Nov 2023, 22:13");
    assert_eq!(long_datetime_styled_in(AT, &zone(0), DateStyle::for_locale("id-ID")), "14 Nov 2023, 22:13");
    assert_eq!(long_datetime_styled_in(AT, &zone(0), DateStyle::for_locale("en-GB")), "14 Nov 2023, 22:13");
    assert_eq!(long_datetime_styled_in(AT, &zone(0), DateStyle::for_locale("ja-JP")), "2023-11-14 22:13");
    assert_eq!(long_datetime_styled_in(AT, &zone(0), DateStyle::for_locale("en-US")), "Nov 14, 2023, 10:13 PM");
    // A 12-hour region with day-first order keeps both.
    assert_eq!(long_datetime_styled_in(AT, &zone(0), DateStyle::for_locale("es-MX")), "14 Nov 2023, 10:13 PM");
    assert_eq!(DateStyle::for_locale(""), DateStyle::EN_US, "an unknown locale keeps the en-US form");
    assert_eq!(DateStyle::for_locale("sr-Latn-RS"), DateStyle::for_locale("sr-RS"), "a script tag is skipped");
}

/// A prompt's turn id is also its `commandId`, and the host refuses one with other characters or
/// more than 128 of them (`is_valid_command_id`).
#[test]
fn a_uuid_is_an_id_the_host_accepts() {
    let ids: std::collections::BTreeSet<String> = (0..200).map(|_| uuid()).collect();
    assert_eq!(ids.len(), 200, "each one is new");
    assert!(ids.iter().all(|id| id.len() == 36 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')), "{ids:?}");
}
