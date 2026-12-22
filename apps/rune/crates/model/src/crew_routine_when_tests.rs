use serde_json::{Value, json};

use super::*;

const ZONE: &str = "Asia/Jakarta";

fn cron(expr: &str) -> Value {
    json!({"kind": "cron", "expr": expr, "timezone": ZONE})
}

fn words(when: &Value) -> Option<String> {
    When::parse(when).words(ZONE, |ms| format!("moment {ms}"))
}

#[test]
fn every_plain_schedule_survives_the_picker_and_reads_as_words() {
    let hour = 3_600_000;
    let cases = [
        (cron("0 8 * * *"), Repeat::Day, "Every day at 08:00"),
        (cron("30 9 * * 1-5"), Repeat::Weekdays, "Weekdays at 09:30"),
        (cron("0 17 * * 5"), Repeat::Week, "Fridays at 17:00"),
        (cron("5 7 * * 0,1,3"), Repeat::Week, "Mondays, Wednesdays and Sundays at 07:05"),
        (cron("0 9 1,15 * *"), Repeat::Month, "The 1st and 15th at 09:00"),
        (json!({"kind": "every", "every_ms": 1_800_000, "anchor_ms": 7}), Repeat::Every, "Every 30 minutes"),
        (json!({"kind": "every", "every_ms": hour, "anchor_ms": 7}), Repeat::Every, "Every hour"),
        (json!({"kind": "every", "every_ms": 6 * hour, "anchor_ms": 7}), Repeat::Every, "Every 6 hours"),
        (json!({"kind": "at", "at": 5_000}), Repeat::Once, "Once, moment 5000"),
    ];
    for (stored, repeat, said) in cases {
        let when = When::parse(&stored);
        assert_eq!(when.repeat, repeat, "{stored}");
        assert_eq!(words(&stored).as_deref(), Some(said));
        assert_eq!(when.compile("Europe/Paris", 1_000, 99).as_ref(), Ok(&stored), "the stored zone and anchor stay");
    }
}

#[test]
fn other_spellings_of_a_plain_cron_are_plain() {
    assert_eq!(words(&cron("0 8 * * MON-FRI")).as_deref(), Some("Weekdays at 08:00"));
    assert_eq!(words(&cron("0 8 * * 7")).as_deref(), Some("Sundays at 08:00"));
    assert_eq!(words(&cron("0 8 * * 0-6")).as_deref(), Some("Every day at 08:00"));
}

#[test]
fn a_schedule_the_picker_cannot_say_is_kept_as_it_came() {
    for stored in [
        cron("*/10 8-18 * * *"),
        cron("0 8 * 1 *"),
        cron("0 8 1 * 1"),
        cron("0 0 8 * * *"),
        json!({"kind": "every", "every_ms": 1_500, "anchor_ms": 0}),
        json!({"kind": "app_items", "server": "mail"}),
    ] {
        let when = When::parse(&stored);
        assert_eq!(when.repeat, Repeat::Custom, "{stored}");
        assert_eq!(words(&stored), None);
        assert_eq!(when.compile(ZONE, 0, 0), Ok(stored));
    }
}

#[test]
fn a_new_schedule_takes_this_devices_zone_and_start() {
    assert_eq!(When::default().compile(ZONE, 0, 0), Ok(cron("0 8 * * *")));
    let every = When { repeat: Repeat::Every, every: 2, every_hours: true, ..When::default() };
    assert_eq!(every.compile(ZONE, 0, 42), Ok(json!({"kind": "every", "every_ms": 7_200_000, "anchor_ms": 42})));
}

#[test]
fn a_schedule_in_another_zone_names_it() {
    let when = When::parse(&cron("0 8 * * *"));
    assert_eq!(when.words("Europe/Paris", |_| String::new()).as_deref(), Some("Every day at 08:00 (Asia/Jakarta)"));
}

#[test]
fn an_empty_choice_is_an_error_to_show() {
    let of = |repeat| When { repeat, ..When::default() };
    let mut week = of(Repeat::Week);
    week.days.clear();
    assert!(week.compile(ZONE, 0, 0).is_err());
    let mut month = of(Repeat::Month);
    month.dates.clear();
    assert!(month.compile(ZONE, 0, 0).is_err());
    let mut every = of(Repeat::Every);
    every.every = 0;
    assert!(every.compile(ZONE, 0, 0).is_err());
    let mut once = of(Repeat::Once);
    once.at = 10;
    assert!(once.compile(ZONE, 10, 0).is_err(), "the moment has passed");
}

#[test]
fn times_and_dates_read_as_typed() {
    assert_eq!(parse_time(" 8:05 "), Some((8, 5)));
    assert_eq!(parse_time("23:59"), Some((23, 59)));
    for bad in ["24:00", "8:5", "8", "", "+8:00", "08:60"] {
        assert_eq!(parse_time(bad), None, "{bad}");
    }
    assert_eq!(parse_dates("15, 1").map(|dates| dates_text(&dates)).as_deref(), Some("1, 15"));
    assert_eq!(parse_dates("1 2,3"), Some(BTreeSet::from([1, 2, 3])));
    for bad in ["", "0", "32", "first"] {
        assert_eq!(parse_dates(bad), None, "{bad}");
    }
}
