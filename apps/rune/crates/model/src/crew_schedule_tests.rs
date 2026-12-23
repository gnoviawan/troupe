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
        "when": {"kind": "cron", "expr": "0 8 * * *", "timezone": "UTC"}, "upcoming": slots,
    })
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
            Went::AllDay { done: 0, held: false },
        ]
    );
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
