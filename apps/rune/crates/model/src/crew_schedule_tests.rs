use serde_json::{Value, json};

use super::*;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * HOUR;
/// A zone seven hours ahead of UTC.
const EAST: i64 = 7 * HOUR;

/// Local midnight in the zone `offset` ahead of UTC.
fn midnight(offset: i64) -> impl Fn(i64) -> i64 {
    move |at| (at + offset).div_euclid(DAY) * DAY - offset
}

fn routine(id: &str, slots: &[i64]) -> Value {
    json!({
        "id": id, "memberId": "mia", "name": id, "enabled": true, "armed": true, "revision": 1,
        "when": {"kind": "cron", "expr": "0 8 * * 1", "timezone": "UTC"}, "upcoming": slots,
    })
}

/// A [`routine`] on another clock.
fn on(id: &str, when: Value, slots: &[i64]) -> Value {
    let mut out = routine(id, slots);
    out["when"] = when;
    out
}

fn cron(expr: &str) -> Value {
    json!({"kind": "cron", "expr": expr, "timezone": "UTC"})
}

fn event(id: &str) -> Value {
    let mut out = routine(id, &[]);
    out["when"] = json!({"kind": "app_items"});
    out
}

fn off(mut routine: Value) -> Value {
    routine["enabled"] = json!(false);
    routine["armed"] = json!(false);
    routine
}

fn proposed(mut routine: Value) -> Value {
    routine["proposed"] = json!(true);
    routine
}

fn list(rows: &[Value]) -> Routines {
    let mut out = Routines::default();
    out.replace(&json!({ "routines": rows })).expect("routines");
    out
}

fn run(id: &str, routine: &str, status: &str, slot: i64, started: i64) -> RoutineRun {
    serde_json::from_value(json!({
        "runId": id, "routineId": routine, "memberId": "mia", "routineName": routine, "status": status,
        "scheduledFor": slot, "startedAt": started, "finishedAt": started + MINUTE,
    }))
    .expect("a run")
}

/// Each day as its offset from `first` in days, with the rows' routine names.
fn names<'a>(days: &[Day<'a>], first: i64) -> Vec<(i64, Vec<&'a str>)> {
    days.iter().map(|d| ((d.start - first) / DAY, d.slots.iter().map(|s| s.name).collect())).collect()
}

#[test]
fn slots_group_by_the_local_day_not_the_utc_one() {
    // 23:30 and 00:30 local, one hour apart and on the same UTC day.
    let today = 10 * DAY - EAST;
    let (late, early) = (today + 23 * HOUR + 30 * MINUTE, today + DAY + 30 * MINUTE);
    let routines = list(&[routine("early", &[early]), routine("late", &[late])]);
    let days = week(&routines, &[], today + 9 * HOUR, midnight(EAST), |_, _| false);
    assert_eq!(names(&days, today), [(0, vec!["late"]), (1, vec!["early"])]);
    let utc = week(&routines, &[], today + 9 * HOUR, midnight(0), |_, _| false);
    assert_eq!(utc.len(), 1, "the same slots share a UTC day");
}

#[test]
fn a_day_with_a_clock_change_is_still_one_day() {
    // The second midnight comes 25 hours after the first, the third 23 hours after that.
    let starts = [0, 25 * HOUR, 48 * HOUR, 72 * HOUR];
    let day_start = |at: i64| starts.iter().copied().filter(|s| *s <= at).max().unwrap_or(0);
    let routines = list(&[routine("a", &[24 * HOUR, 26 * HOUR, 49 * HOUR])]);
    let days = week(&routines, &[], HOUR, day_start, |_, _| false);
    let first: Vec<i64> = days.iter().take(3).map(|d| d.start).collect();
    assert_eq!(first, starts[..3]);
}

#[test]
fn the_same_time_a_week_on_is_listed_and_empty_days_are_not() {
    let routines = list(&[routine("weekly", &[7 * DAY + 8 * HOUR])]);
    let days = week(&routines, &[], 9 * HOUR, midnight(0), |_, _| false);
    assert_eq!(names(&days, 0), [(7, vec!["weekly"])]);
}

#[test]
fn a_run_takes_the_place_of_its_slot() {
    let slot = 8 * HOUR;
    let routines = list(&[routine("sweep", &[slot, 20 * HOUR])]);
    let runs = [run("r", "sweep", "succeeded", slot, slot + 5)];
    let days = week(&routines, &runs, slot - 1, midnight(0), |_, _| false);
    let went: Vec<Went> = days[0].slots.iter().map(|s| s.went).collect();
    assert_eq!(went, [Went::Run(&runs[0]), Went::Later]);
    assert_eq!(days[0].slots[0].at, slot);
}

#[test]
fn a_slot_that_passed_without_a_run_is_not_still_to_come() {
    let routines = list(&[routine("a", &[8 * HOUR])]);
    assert!(week(&routines, &[], 9 * HOUR, midnight(0), |_, _| false).is_empty());
}

#[test]
fn a_catch_up_run_stands_where_it_began_and_yesterdays_runs_are_not_today() {
    let now = 5 * DAY + 10 * HOUR;
    let runs = [
        run("late", "a", "succeeded", 4 * DAY + 8 * HOUR, 5 * DAY + 9 * HOUR),
        run("old", "a", "succeeded", 4 * DAY + 7 * HOUR, 4 * DAY + 7 * HOUR),
    ];
    let routines = list(&[routine("a", &[])]);
    let days = week(&routines, &runs, now, midnight(0), |_, _| false);
    let rows: Vec<i64> = days.iter().flat_map(|d| &d.slots).map(|s| s.at).collect();
    assert_eq!(rows, [5 * DAY + 9 * HOUR]);
}

#[test]
fn the_hosts_own_count_goes_before_the_runs_listed_here() {
    let mut mail = event("mail");
    mail["eventsToday"] = json!(9);
    let runs = [run("1", "mail", "succeeded", HOUR, HOUR)];
    let routines = list(&[mail]);
    let days = week(&routines, &runs, 9 * HOUR, midnight(0), |_, _| false);
    let went: Vec<Went> = days.iter().flat_map(|d| &d.slots).map(|s| s.went).collect();
    assert_eq!(went, [Went::AllDay { done: 9, held: false }], "one row, today only");
}

#[test]
fn an_event_routine_is_one_row_today_with_its_count_and_its_failures_beside_it() {
    let runs = [
        run("1", "mail", "succeeded", HOUR, HOUR),
        run("2", "mail", "succeeded", 2 * HOUR, 2 * HOUR),
        run("3", "mail", "failed", 3 * HOUR, 3 * HOUR),
        run("4", "mail", "skipped", 4 * HOUR, 4 * HOUR),
    ];
    let routines = list(&[event("mail"), event("quiet"), routine("noon", &[12 * HOUR])]);
    let days = week(&routines, &runs, 9 * HOUR, midnight(0), |_, _| false);
    assert_eq!(days.len(), 1, "it has no slot on the days ahead");
    let went: Vec<Went> = days[0].slots.iter().map(|s| s.went).collect();
    assert_eq!(
        went,
        [
            Went::Run(&runs[2]),
            Went::Later,
            Went::AllDay { done: 2, held: false },
            Went::AllDay { done: 0, held: false },
        ]
    );
}

#[test]
fn a_routine_with_many_slots_in_a_day_reads_as_one_row() {
    let slots: Vec<i64> = (10..16).map(|h| h * HOUR).collect();
    let routines = list(&[routine("often", &slots)]);
    let runs = [run("1", "often", "succeeded", 8 * HOUR, 8 * HOUR)];
    let days = week(&routines, &runs, 9 * HOUR, midnight(0), |_, _| false);
    assert_eq!(days[0].slots.len(), 1);
    assert_eq!(days[0].slots[0].at, 10 * HOUR, "the next one");
    assert_eq!(days[0].slots[0].went, Went::Often { done: 1, held: false });
}

#[test]
fn a_run_still_going_or_stopped_keeps_its_row() {
    let slots: Vec<i64> = (10..16).map(|h| h * HOUR).collect();
    let routines = list(&[routine("often", &slots), event("mail")]);
    let runs = [
        run("going", "often", "running", 9 * HOUR, 9 * HOUR),
        run("done", "often", "succeeded", 8 * HOUR, 8 * HOUR),
        run("stopped", "mail", "cancelled", 7 * HOUR, 7 * HOUR),
    ];
    let days = week(&routines, &runs, 9 * HOUR, midnight(0), |_, _| false);
    let went: Vec<Went> = days[0].slots.iter().map(|s| s.went).collect();
    assert_eq!(
        went,
        [
            Went::Run(&runs[2]),
            Went::Run(&runs[0]),
            Went::Often { done: 1, held: false },
        ]
    );
}

#[test]
fn an_event_routine_that_only_failed_today_is_one_row() {
    let runs = [run("1", "mail", "failed", 3 * HOUR, 3 * HOUR)];
    let routines = list(&[event("mail")]);
    let went = |held: bool| -> Vec<Went> {
        let days = week(&routines, &runs, 9 * HOUR, midnight(0), |_, _| held);
        days.iter().flat_map(|d| &d.slots).map(|s| s.went).collect()
    };
    assert_eq!(went(false), [Went::Run(&runs[0])]);
    assert_eq!(went(true), [Went::Run(&runs[0]), Went::AllDay { done: 0, held: true }], "that it is paused is news");
}

#[test]
fn what_is_off_proposed_or_paused_never_reads_as_to_come() {
    let slot = 12 * HOUR;
    let routines = list(&[off(routine("off", &[slot])), proposed(routine("new", &[slot])), routine("held", &[slot])]);
    let days = week(&routines, &[], 9 * HOUR, midnight(0), |_, at| at == slot);
    assert_eq!(names(&days, 0), [(0, vec!["held"])]);
    assert_eq!(days[0].slots[0].went, Went::Held);
    assert_eq!(paused(&routines, 0).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["off"]);
    assert_eq!(proposals(&routines).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["new"]);
}

#[test]
fn the_summary_counts_what_is_set_up_paused_and_failed_yesterday() {
    let now = 5 * DAY + 9 * HOUR;
    let mut over = off(routine("over", &[]));
    over["when"] = json!({"kind": "at", "at": DAY});
    let routines = list(&[routine("a", &[]), off(routine("b", &[])), proposed(routine("c", &[])), over]);
    let runs = [
        run("today", "a", "failed", 5 * DAY + HOUR, 5 * DAY + HOUR),
        run("yesterday", "a", "failed", 4 * DAY + HOUR, 4 * DAY + HOUR),
        run("before", "a", "failed", 3 * DAY + HOUR, 3 * DAY + HOUR),
    ];
    let line = |runs: &[RoutineRun]| summary(&routines, runs, now, 5 * DAY, 4 * DAY, false);
    assert_eq!(line(&runs), "2 routines · 1 paused · 1 failed yesterday");
    let cut = summary(&routines, &runs, now, 5 * DAY, 4 * DAY, true);
    assert_eq!(cut, "2 routines · 1 paused · at least 1 failed yesterday");
    assert_eq!(line(&[]), "2 routines · 1 paused");
    assert_eq!(summary(&list(&[routine("a", &[])]), &[], now, 5 * DAY, 4 * DAY, true), "1 routine");
}

#[test]
fn a_routine_of_every_day_is_one_row_and_on_no_day() {
    let slots: Vec<i64> = (0..7).map(|day| day * DAY + 8 * HOUR).collect();
    let routines = list(&[on("sweep", cron("0 8 * * *"), &slots), routine("weekly", &[2 * DAY + 9 * HOUR])]);
    let runs = [run("r", "sweep", "succeeded", 8 * HOUR, 8 * HOUR)];
    let now = 9 * HOUR;
    let days = week(&routines, &runs, now, midnight(0), |_, _| false);
    assert_eq!(names(&days, 0), [(2, vec!["weekly"])], "not the sweep, nor its run of today");
    let rows = daily(&routines, &runs, now, midnight(0), |_, _| false);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].routine.name.as_str(), rows[0].next, rows[0].often), ("sweep", Some(DAY + 8 * HOUR), false));
    assert_eq!((rows[0].last, rows[0].ran, rows[0].failed), (Some(&runs[0]), 1, 0));
}

#[test]
fn what_runs_on_each_day_of_the_week_is_told_from_what_does_not() {
    let all = [
        on("day", cron("0 8 * * *"), &[]),
        on("seven", cron("0 8 * * 0-6"), &[]),
        on("twice", cron("0 8,20 * * *"), &[]),
        on("half-hour", json!({"kind": "every", "every_ms": 1_800_000, "anchor_ms": 0}), &[]),
        on("two-days", json!({"kind": "every", "every_ms": 172_800_000, "anchor_ms": 0}), &[]),
        on("weekdays", cron("0 8 * * 1-5"), &[]),
        on("first", cron("0 8 1 * *"), &[]),
        on("once", json!({"kind": "at", "at": DAY}), &[]),
        event("mail"),
        off(on("off", cron("0 8 * * *"), &[])),
        proposed(on("new", cron("0 8 * * *"), &[])),
    ];
    let routines = list(&all);
    let rows = daily(&routines, &[], HOUR, midnight(0), |_, _| false);
    let names: Vec<&str> = rows.iter().map(|d| d.routine.name.as_str()).collect();
    assert_eq!(names, ["day", "half-hour", "seven", "twice"]);
}

#[test]
fn daily_rows_go_by_the_time_of_day_and_those_that_run_often_come_last() {
    let routines = list(&[
        on("often", cron("*/30 * * * *"), &[10 * HOUR, 10 * HOUR + 30 * MINUTE]),
        on("evening", cron("0 20 * * *"), &[20 * HOUR]),
        on("morning", cron("0 8 * * *"), &[DAY + 8 * HOUR]),
    ]);
    let runs = [
        run("1", "often", "succeeded", 8 * HOUR, 8 * HOUR),
        run("2", "often", "failed", 8 * HOUR + 30 * MINUTE, 8 * HOUR + 30 * MINUTE),
        run("3", "often", "skipped", 9 * HOUR, 9 * HOUR),
        run("old", "often", "failed", -HOUR, -HOUR),
    ];
    let rows = daily(&routines, &runs, 9 * HOUR + MINUTE, midnight(0), |_, at| at == 20 * HOUR);
    let names: Vec<(&str, bool, bool)> = rows.iter().map(|d| (d.routine.name.as_str(), d.often, d.held)).collect();
    assert_eq!(names, [("morning", false, false), ("evening", false, true), ("often", true, false)]);
    let often = rows[2];
    assert_eq!((often.ran, often.failed, often.last), (2, 1, Some(&runs[2])), "yesterday's does not count");
}

#[test]
fn a_pause_counts_the_starts_it_skips() {
    let now = 10 * DAY;
    let until = now + 2 * DAY;
    let nobody = |_: &CrewRoutine, _: i64| false;
    let rows = [
        routine("daily", &[now + HOUR, now + HOUR + DAY, now + HOUR + 2 * DAY]),
        // The slot at the very end of the pause runs.
        routine("weekly", &[until]),
        off(routine("off", &[now + HOUR])),
        proposed(routine("proposed", &[now + HOUR])),
    ];
    assert_eq!(skips(&list(&rows), now, until, nobody), Some(Skips { times: 2, least: false }));
    assert_eq!(skips(&list(&rows), now, now + MINUTE, nobody), Some(Skips { times: 0, least: false }));
    assert_eq!(skips(&list(&rows), now, until, |_, _| true), Some(Skips { times: 0, least: false }), "paused already");
}

#[test]
fn a_pause_never_says_that_nothing_would_start_when_something_can() {
    let now = 10 * DAY;
    let nobody = |_: &CrewRoutine, _: i64| false;
    let arrives = list(&[event("mail")]);
    assert_eq!(skips(&arrives, now, now + DAY, nobody), None);
    let both = list(&[event("mail"), routine("daily", &[now + HOUR])]);
    assert_eq!(skips(&both, now, now + DAY, nobody), Some(Skips { times: 1, least: false }));
    // Twenty slots are all the host lists of one routine.
    let often: Vec<i64> = (1..=20).map(|n| now + n * HOUR).collect();
    let often = list(&[routine("hourly", &often)]);
    assert_eq!(skips(&often, now, now + 2 * DAY, nobody), Some(Skips { times: 20, least: true }));
    assert_eq!(skips(&often, now, now + 10 * HOUR, nobody), Some(Skips { times: 9, least: false }));
    // Nor does it list a slot more than a week ahead.
    let later = list(&[routine("weekly", &[])]);
    assert_eq!(skips(&later, now, now + 7 * DAY + HOUR, nobody), None);
}
