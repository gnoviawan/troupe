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
        cron("0 8 1 * 1"),
        cron("*/7 * * * *"),
        cron("0 */5 * * *"),
        cron("0 8 */2 * *"),
        cron("5,50 8 * * *"),
        cron("0 18-8 * * *"),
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
fn a_schedule_outside_the_picker_still_reads_as_words() {
    for (expr, said) in [
        ("0 8-17 * * 1-5", "Every hour from 08:00 to 17:00 on weekdays"),
        ("*/10 8-18 * * *", "Every 10 minutes from 08:00 to 18:50"),
        ("* 9 * * *", "Every minute from 09:00 to 09:59"),
        ("*/15 * * * 6,0", "Every 15 minutes on Saturdays and Sundays"),
        ("30 * * * *", "Every hour at 30 past"),
        ("0 */6 * * *", "Every 6 hours from 00:00"),
        ("0 8,12,17 * * *", "Every day at 08:00, 12:00 and 17:00"),
        ("0 8,12 * * 1", "At 08:00 and 12:00 on Mondays"),
        ("0 8 * 1 *", "Every day at 08:00 in January"),
        ("0 8 1 1,7 *", "At 08:00 on the 1st in January and July"),
    ] {
        let stored = cron(expr);
        let when = When::parse(&stored);
        assert_eq!(when.repeat, Repeat::Custom, "{expr}");
        assert_eq!(words(&stored).as_deref(), Some(said));
        assert_eq!(when.compile(ZONE, 0, 0), Ok(stored));
    }
    let seconds = json!({"kind": "every", "every_ms": 90_000, "anchor_ms": 0});
    assert_eq!(words(&seconds).as_deref(), Some("Every 90 seconds"));
}

#[test]
fn an_interval_counts_from_its_anchor_as_the_host_does() {
    let hour = 3_600_000;
    let when = When::parse(&json!({"kind": "every", "every_ms": 6 * hour, "anchor_ms": 100 * hour}));
    assert_eq!(when.next_every(0, hour, 2), [100 * hour, 106 * hour], "the first run is the anchor");
    assert_eq!(when.next_every(0, 100 * hour, 2), [106 * hour, 112 * hour]);
    let new = When { repeat: Repeat::Every, every: 30, ..When::default() };
    assert_eq!(new.next_every(hour, hour, 1), [hour + 1_800_000]);
    assert!(When::default().next_every(0, 0, 2).is_empty());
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
    assert_eq!(when.other_zone(ZONE), None);
    let mut moved = when.clone();
    assert_eq!(moved.other_zone("Europe/Paris"), Some(ZONE));
    moved.use_zone("Europe/Paris");
    assert_eq!(moved.words("Europe/Paris", |_| String::new()).as_deref(), Some("Every day at 08:00"));
    assert_ne!(moved, when, "a new zone is a change");
}

#[test]
fn a_device_with_no_zone_says_utc() {
    let new = When::default();
    assert_eq!(new.words("", |_| String::new()).as_deref(), Some("Every day at 08:00 (UTC)"));
    assert_eq!(new.words(ZONE, |_| String::new()).as_deref(), Some("Every day at 08:00"));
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

#[test]
fn a_schedule_has_a_short_form_for_the_week_view() {
    let of = |when: &Value| {
        let when = When::parse(when);
        (when.cadence(), when.brief())
    };
    for (stored, cadence, brief) in [
        (cron("0 8 * * *"), "Daily", "Daily"),
        (cron("0 17 * * 5"), "Weekly", "Fri"),
        (cron("0 17 * * 0,1"), "Weekly", "Mon, Sun"),
        (cron("0 17 * * 1,3,5"), "Weekly", "3 days"),
        (cron("0 9 1,15 * *"), "Monthly", "1st, 15th"),
        (json!({"kind": "every", "every_ms": 1_800_000, "anchor_ms": 7}), "Every 30 minutes", "Often"),
        (json!({"kind": "at", "at": 5_000}), "Once", "Once"),
    ] {
        assert_eq!(of(&stored), (Some(cadence.to_owned()), brief.to_owned()));
    }
    assert_eq!(of(&json!({"kind": "app_items"})), (None, "Custom".to_owned()));
}

#[test]
fn dates_that_short_months_do_not_have_are_named() {
    for (expr, said) in [
        ("0 8 31 * *", Some("Skipped in months without a 31st.")),
        ("0 8 30 * *", Some("Skipped in months without a 30th.")),
        ("0 8 29 * *", Some("Skipped in months without a 29th.")),
        ("0 8 1,31 * *", Some("The 31st is skipped in months without it.")),
        ("0 8 15,30,31 * *", Some("The 30th and 31st are skipped in months without them.")),
        ("0 8 28 * *", None),
        ("0 8 * * *", None),
        // Outside the picker: twice that day, and months that have the date or do not.
        ("0 8,17 31 * *", Some("Skipped in months without a 31st.")),
        ("0 8 31 1,3 *", None),
        ("0 8 30 1,2 *", Some("Skipped in months without a 30th.")),
    ] {
        assert_eq!(When::parse(&cron(expr)).skipped().as_deref(), said, "{expr}");
    }
}
