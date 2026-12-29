use super::*;

const DAY: i64 = 86_400_000;

fn noon() -> i64 {
    moment_ms(Minute { year: 2026, month: 12, day: 17, hour: 12, minute: 0 }).expect("a real minute")
}

#[test]
fn a_minute_survives_the_round_trip() {
    let at = minute(noon());
    assert_eq!((at.year, at.month, at.day, at.hour, at.minute), (2026, 12, 17, 12, 0));
    assert_eq!(moment_ms(at), Some(noon()));
}

#[test]
fn slots_and_endings_name_their_day() {
    let now = noon();
    assert_eq!(slot(now + 3 * 3_600_000, now), "Today 15:00");
    assert_eq!(slot(now + DAY, now), "Tomorrow 12:00");
    assert_eq!(slot(now + 2 * DAY, now), "Sat 12:00");
    assert_eq!(slot(now + 8 * DAY, now), "25 Dec 12:00");
    assert_eq!(ended(now, now), "12:00");
    assert_eq!(ended(now - DAY, now), "Yesterday");
    assert_eq!(ended(now - 3 * DAY, now), "14 Dec");
    assert_eq!((said_on(now, now).as_str(), said_on(now - DAY, now).as_str()), ("12:00", "Yesterday"));
    assert_eq!((said_on(now - 3 * DAY, now).as_str(), said_on(now, now + 30 * DAY).as_str()), ("14 December", "17 December 2026"));
    let days = [0, 1, 2, 6, 7].map(|back| since(now - back * DAY, now));
    assert_eq!(days, ["12:00", "yesterday", "Tuesday", "Friday", "10 December"]);
    assert_eq!(long_day(now), "Thursday 17 December");
    let days = [0, 1, 6, 400].map(|back| day_name(now - back * DAY, now));
    assert_eq!(days, ["Today", "Yesterday", "Fri 11 Dec", "Wed 12 Nov 2025"]);
    assert_eq!(weekday_date(now), "Thu 17 Dec");
    assert_eq!((weekday(now), day_date(now).as_str()), ("Thursday", "17 Dec"));
    assert_eq!(date_at_from(now, now), "17 Dec at 12:00");
    assert!(is_tomorrow(now + DAY, now) && !is_tomorrow(now, now));
}

#[test]
fn slots_in_a_sentence_name_each_day_once() {
    let now = noon();
    let hour = 3_600_000;
    let next = |ahead: &[i64]| slots_ahead(&ahead.iter().map(|hours| now + hours * hour).collect::<Vec<_>>(), now);
    assert_eq!(next(&[3]), "today at 15:00");
    assert_eq!(next(&[20, 21, 22]), "tomorrow at 08:00, 09:00 and 10:00");
    assert_eq!(next(&[3, 24, 48]), "today at 15:00, then tomorrow at 12:00, then Sat at 12:00");
    assert_eq!(next(&[24, 25, 8 * 24]), "tomorrow at 12:00 and 13:00, then 25 Dec at 12:00");
}

#[test]
fn another_year_is_named() {
    let now = noon();
    let later = moment_ms(Minute { year: 2027, month: 12, day: 17, hour: 8, minute: 0 }).expect("a real minute");
    assert_eq!(date_at_from(later, now), "17 Dec 2027 at 08:00");
    assert_eq!(slot(later, now), "17 Dec 2027 08:00");
    assert_eq!(ended(now, later), "17 Dec 2026");
}

#[test]
fn a_skipped_minute_is_stepped_over() {
    // The clocks go from 02:00 to 03:00. Moments count from midnight.
    let at = |hour, minute| Minute { year: 2026, month: 3, day: 29, hour, minute };
    let local = |ms: i64| {
        let passed = ms / 60_000;
        let shown = if passed < 120 { passed } else { passed + 60 };
        at((shown / 60) as u8, (shown % 60) as u8)
    };
    let noon = |_: Minute| Some(11 * 3_600_000);
    let step = |later| over_gap(at(2, 30), later, noon, local).map(local);
    assert_eq!(step(true), Some(at(3, 30)));
    assert_eq!(step(false), Some(at(1, 30)));
}

#[test]
fn a_real_minute_is_kept() {
    assert_eq!(moment_toward(minute(noon()), noon() - DAY), Some(noon()));
}

#[test]
fn a_schedule_is_counted_over_the_days_and_months_that_have_it() {
    let next = |expr: &str, now: i64| {
        let when = When::parse(&serde_json::json!({"kind": "cron", "expr": expr, "timezone": "UTC"}));
        slots(&when, now, 2).into_iter().map(|at| slot(at, now)).collect::<Vec<_>>()
    };
    // Noon on Thursday 17 December.
    let now = noon();
    assert_eq!(next("0 8 * * *", now), ["Tomorrow 08:00", "Sat 08:00"]);
    assert_eq!(next("30 15 * * 1-5", now), ["Today 15:30", "Tomorrow 15:30"]);
    assert_eq!(next("0 9 * * 0,3", now), ["Sun 09:00", "Wed 09:00"]);
    assert_eq!(next("0 8 31 * *", now), ["31 Dec 08:00", "31 Jan 2027 08:00"]);
    let august = moment_ms(Minute { year: 2026, month: 8, day: 31, hour: 12, minute: 0 }).expect("a real minute");
    assert_eq!(next("0 8 31 * *", august), ["31 Oct 08:00", "31 Dec 08:00"], "September and November have none");
    assert!(next("0 8-17 * * *", now).is_empty(), "only the host counts what the picker cannot say");
}
