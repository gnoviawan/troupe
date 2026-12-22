use serde_json::{Value, json};

use super::*;

fn routine(id: &str, member: &str) -> Value {
    json!({
        "id": id, "memberId": member, "name": id, "message": "Do it", "enabled": true, "proposed": false,
        "when": {"kind": "cron", "expr": "0 8 * * *", "timezone": "UTC"}, "whenLabel": "raw",
        "missed": "run_once", "revision": 1, "upcoming": [], "lastRun": null, "createdBy": "user",
    })
}

fn run(status: &str, extra: Value) -> RoutineRun {
    let mut out = json!({
        "runId": "run", "routineId": "a", "routineName": "Sweep", "memberId": "mia", "trigger": "schedule",
        "scheduledFor": 0, "startedAt": 0, "finishedAt": 60_000, "status": status, "stopReason": null, "summary": null,
    });
    for (key, value) in extra.as_object().expect("an object") {
        out[key] = value.clone();
    }
    serde_json::from_value(out).expect("a run")
}

fn list(rows: &[Value]) -> Routines {
    let mut out = Routines::default();
    out.replace(&json!({ "routines": rows })).expect("routines");
    out
}

#[test]
fn a_frame_replaces_the_whole_list_and_says_what_is_new() {
    let mut routines = Routines::default();
    assert_eq!(routines.count("mia"), None, "unknown until the host answers");
    let mut waiting = routine("old", "mia");
    waiting["proposed"] = json!(true);
    let first = routines.replace(&json!({"routines": [waiting, routine("a", "mia")]})).expect("a frame");
    assert_eq!(first, Change::default(), "nothing in the first list is news");
    assert_eq!(routines.count("mia"), Some(2));

    let mut fresh = routine("fresh", "leo");
    fresh["proposed"] = json!(true);
    let mut ran = routine("a", "mia");
    ran["lastRun"] = json!({"runId": "r", "status": "running", "startedAt": 5, "finishedAt": null});
    let change = routines.replace(&json!({"routines": [ran, fresh]})).expect("a frame");
    assert_eq!(change.proposals, [("leo".to_owned(), "fresh".to_owned())]);
    assert_eq!(change.ran, [("mia".to_owned(), "a".to_owned())]);
    assert!(routines.get("old").is_none(), "a routine missing from the frame is gone");
}

#[test]
fn an_unreadable_frame_keeps_the_list() {
    let mut routines = list(&[routine("a", "mia")]);
    assert!(routines.replace(&json!({"members": []})).is_err());
    assert!(routines.get("a").is_some());
}

#[test]
fn a_members_proposals_come_first_and_the_rest_keep_the_hosts_order() {
    let mut proposal = routine("p", "mia");
    proposal["proposed"] = json!(true);
    let routines = list(&[routine("b", "mia"), routine("x", "leo"), routine("a", "mia"), proposal]);
    let ids: Vec<_> = routines.of("mia").iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["p", "b", "a"]);
}

#[test]
fn a_reply_never_undoes_a_newer_frame() {
    let mut newer = routine("a", "mia");
    newer["revision"] = json!(3);
    newer["name"] = json!("Newer");
    let mut routines = list(&[newer]);
    let late: CrewRoutine = serde_json::from_value(routine("a", "mia")).expect("a routine");
    routines.upsert(late);
    assert_eq!(routines.get("a").map(|r| r.name.as_str()), Some("Newer"));
}

#[test]
fn coming_up_is_the_soonest_slots_of_what_is_on() {
    let with = |id: &str, slots: &[i64]| {
        let mut out = routine(id, "mia");
        out["upcoming"] = json!(slots);
        out
    };
    let mut off = with("off", &[11]);
    off["enabled"] = json!(false);
    let mut proposed = with("proposed", &[12]);
    proposed["proposed"] = json!(true);
    let routines = list(&[with("a", &[5, 20, 40]), with("b", &[30]), off, proposed]);
    let next: Vec<_> = routines.coming_up(10, 3).into_iter().map(|(at, r)| (at, r.id.as_str())).collect();
    assert_eq!(next, [(20, "a"), (30, "b"), (40, "a")]);
}

#[test]
fn a_run_over_fifteen_minutes_behind_its_slot_was_late() {
    let clock = |ms: i64| format!("minute {}", ms / 60_000);
    let on_time = run("succeeded", json!({"startedAt": LATE_MS}));
    assert!(!on_time.late());
    let late = run("succeeded", json!({"startedAt": LATE_MS + 60_000, "summary": "42 emails"}));
    assert!(late.late());
    assert_eq!(late.line("Mia", clock), "Ran at minute 16 when the computer woke");
    assert_eq!(late.result("Mia", clock), "42 emails");
    assert!(!run("failed", json!({"startedAt": LATE_MS * 2})).late(), "a failed run says why it failed");
}

#[test]
fn every_stop_reason_has_plain_words() {
    for (reason, words) in [
        ("paused", "Paused, didn't run"),
        ("member_busy", "Mia was busy"),
        ("missed", "Skipped, the computer was asleep"),
        ("still_working", "Still working after 2 hours"),
        ("member_gone", "Mia isn't on the crew any more"),
        ("app_unavailable: Gmail", "Gmail is signed out or unavailable"),
        ("app_items_invalid", "Couldn't read what's new"),
        ("host_stopped", "Troupe stopped mid-run"),
        ("overlap", "Still running from last time"),
        ("node exploded", "Didn't finish"),
    ] {
        let failed = run("failed", json!({ "stopReason": reason }));
        assert_eq!(failed.line("Mia", |_| String::new()), words);
    }
    assert_eq!(run("cancelled", json!({})).line("Mia", |_| String::new()), "You stopped it");
    assert_eq!(run("failed", json!({"stopReason": "app_unavailable: Gmail"})).signed_out_app(), Some("Gmail"));
    assert_eq!(run("failed", json!({"stopReason": "missed"})).signed_out_app(), None);
}

#[test]
fn runs_come_newest_first_without_the_unreadable_ones() {
    let runs = parse_runs(&json!({"runs": [
        {"runId": "old", "routineId": "a", "memberId": "mia", "status": "succeeded", "startedAt": 1, "finishedAt": 100},
        {"broken": true},
        {"runId": "new", "routineId": "a", "memberId": "mia", "status": "a_later_state", "startedAt": 9},
        {"runId": "mid", "routineId": "a", "memberId": "mia", "status": "succeeded", "startedAt": 5, "finishedAt": 50},
    ]}));
    let ids = |runs: Vec<&RoutineRun>| runs.iter().map(|r| r.run_id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(runs.iter().collect()), ["new", "mid", "old"]);
    assert_eq!(runs[0].status, RunStatus::Unknown);
    assert_eq!(ids(done_since(&runs, 60)), ["old"]);
}

#[test]
fn a_routines_post_is_told_from_a_persons_message() {
    assert_eq!(chat_marker("Routine · Sweep\nSort it.\nThen stop."), Some(("Sweep", "Sort it.\nThen stop.")));
    assert_eq!(chat_marker("Routine · Sweep"), Some(("Sweep", "")));
    assert_eq!(chat_marker("Routine · \nSort it."), None);
    assert_eq!(chat_marker("What is a Routine · here?"), None);
}

#[test]
fn a_name_comes_from_what_the_routine_does() {
    assert_eq!(name_from("\n Sort the inbox. \nThen stop."), "Sort the inbox");
    let long = name_from("Total the sales from Monday to Friday and then list every unpaid invoice");
    assert_eq!(long, "Total the sales from Monday to Friday and then");
    assert!(name_from(&"x".repeat(500)).chars().count() <= MAX_NAME_CHARS);
}

#[test]
fn clipping_keeps_whole_characters() {
    assert_eq!(clip_bytes("héllo", 2), "h");
    assert_eq!(clip_bytes("héllo", 3), "hé");
    assert_eq!(clip_bytes("hi", 10), "hi");
}
