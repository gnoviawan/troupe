use std::sync::LazyLock;

use serde_json::json;

use super::*;

fn run(routine: &str, status: &str, trigger: &str, at: i64) -> RoutineRun {
    let reason = (status == "skipped").then_some("paused");
    serde_json::from_value(json!({
        "runId": format!("{routine}-{at}"), "routineId": routine, "memberId": "leo", "routineName": routine, "status": status,
        "trigger": trigger, "scheduledFor": at, "startedAt": at, "stopReason": reason,
    }))
    .expect("a run")
}

fn row<'a>(routine: &'a str, at: &[i64]) -> Skipped<'a> {
    static LEO: LazyLock<Whose> = LazyLock::new(|| Whose::Member("leo".into()));
    Skipped { routine, whose: &LEO, at: at.to_vec() }
}

#[test]
fn a_routine_stands_once_with_every_time_it_was_skipped() {
    let runs = [
        run("sweep", "skipped", "scheduled", 50),
        run("promo", "skipped", "scheduled", 40),
        run("sweep", "skipped", "scheduled", 30),
        run("sweep", "succeeded", "scheduled", 20),
        // Of a pause that is over.
        run("sweep", "skipped", "scheduled", 10),
    ];
    assert_eq!(skipped_by_the_pause(&runs), Skips { rows: vec![row("sweep", &[50, 30]), row("promo", &[40])], whole: true });
}

#[test]
fn a_run_a_person_started_does_not_end_the_pause() {
    let runs = [run("sweep", "succeeded", "manual", 60), run("sweep", "skipped", "scheduled", 50)];
    assert_eq!(skipped_by_the_pause(&runs).rows, [row("sweep", &[50])]);
}

#[test]
fn what_was_skipped_for_another_reason_is_not_the_pauses() {
    let mut busy = run("sweep", "skipped", "scheduled", 50);
    busy.stop_reason = Some("busy".into());
    assert!(skipped_by_the_pause(&[busy]).rows.is_empty());
}

#[test]
fn a_list_that_ends_in_the_pause_is_not_counted() {
    let all = |n: usize| (0..n).map(|n| run("hourly", "skipped", "scheduled", 1_000 - n as i64)).collect::<Vec<_>>();
    assert!(skipped_by_the_pause(&all(RUNS_LISTED - 1)).whole);
    assert!(!skipped_by_the_pause(&all(RUNS_LISTED)).whole);
}
