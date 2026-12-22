use serde_json::{Value, json};

use super::*;

fn routine(id: &str, member: &str) -> Value {
    json!({
        "id": id, "memberId": member, "name": id, "message": "Do it", "enabled": true, "proposed": false,
        "when": {"kind": "cron", "expr": "0 8 * * *", "timezone": "UTC"}, "whenLabel": "raw",
        "missed": "run_once", "armed": true, "revision": 1, "approvedRevision": 1, "upcoming": [],
        "consecutiveErrors": 0, "unseenFailures": 0, "createdAt": 1, "updatedAt": 1,
    })
}

fn run(status: &str, extra: Value) -> RoutineRun {
    let mut out = json!({
        "runId": "run", "routineId": "a", "routineName": "Sweep", "memberId": "mia", "trigger": "scheduled",
        "scheduledFor": 0, "startedAt": 0, "finishedAt": 60_000, "status": status,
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
    assert!(first.is_empty(), "nothing in the first list is news");
    assert_eq!(routines.count("mia"), Some(2));

    let mut fresh = routine("fresh", "leo");
    fresh["proposed"] = json!(true);
    let mut ran = routine("a", "mia");
    ran["lastRun"] = json!({"runId": "r", "status": "failed", "finishedAt": 5});
    ran["unseenFailures"] = json!(1);
    let news = routines.replace(&json!({"routines": [ran, fresh]})).expect("a frame");
    assert_eq!(news, [("leo".to_owned(), "fresh".to_owned())]);
    assert_eq!(routines.get("a").map(|r| r.unseen_failures), Some(1));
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
    let next = |held: fn(&str, i64) -> bool| -> Vec<i64> {
        routines.coming_up(10, 3, held).into_iter().map(|(at, _)| at).collect()
    };
    assert_eq!(next(|_, _| false), [20, 30, 40]);
    assert_eq!(next(|_, at| at < 30), [30, 40], "the crew is paused until then");
    assert!(next(|member, _| member == "mia").is_empty());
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
fn a_one_time_routine_says_why_it_missed_its_only_moment() {
    for (reason, skipped, failed) in [
        ("paused", "Paused, didn't run", "Paused when it was due"),
        ("member_busy", "Mia was busy", "Mia was busy when it was due"),
        ("overlap", "Still running from last time", "The run before was still going when it was due"),
    ] {
        let line = |status| run(status, json!({ "stopReason": reason })).line("Mia", |_| String::new());
        assert_eq!(line("skipped"), skipped);
        assert_eq!(line("failed"), failed);
    }
}

#[test]
fn only_a_one_time_routine_whose_moment_is_gone_is_spent() {
    let of = |change: &dyn Fn(&mut Value)| {
        let mut out = routine("a", "mia");
        out["when"] = json!({"kind": "at", "at": 5});
        out["enabled"] = json!(false);
        out["armed"] = json!(false);
        change(&mut out);
        serde_json::from_value::<CrewRoutine>(out).expect("a routine").spent(6)
    };
    assert!(of(&|_| {}), "the host turned it off");
    assert!(of(&|r| r["enabled"] = json!(true)));
    assert!(!of(&|r| r["when"]["at"] = json!(7)), "paused before its moment");
    assert!(!of(&|r| r["armed"] = json!(true)), "its moment is ahead");
    assert!(!of(&|r| r["proposed"] = json!(true)), "nobody approved it");
    assert!(!of(&|r| r["when"] = json!({"kind": "every", "every_ms": 60_000, "anchor_ms": 0})));
}

#[test]
fn the_refusal_of_a_past_time_is_told_from_the_others() {
    assert!(time_has_passed("the time of this routine has passed; pick a new time"));
    assert!(!time_has_passed("name must be one line of 1 to 80 characters"));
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
        ("stranded", "Troupe stopped mid-run"),
        ("turn_failed", "Mia couldn't finish it"),
        ("chat_unavailable", "Mia's chat didn't open"),
        ("agent_did_not_start", "Mia's agent didn't start"),
        ("routines_unavailable", "Routines weren't running on this computer"),
        ("not_a_routine", "It was changed outside Crew"),
        ("overlap", "Still running from last time"),
        ("node exploded", "Didn't finish"),
    ] {
        assert_eq!(reason_words(reason, "Mia"), words);
    }
    assert_eq!(run("failed", json!({})).line("Mia", |_| String::new()), "Didn't finish");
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
    assert_eq!(name_from("Sort\tthe  inbox"), "Sort the inbox");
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

#[test]
fn a_full_list_of_runs_is_cut_unless_it_reaches_far_enough_back() {
    const DAY: i64 = 24 * 3_600_000;
    let mut runs: Vec<RoutineRun> = (0..99).map(|_| run("succeeded", json!({"startedAt": 9 * DAY}))).collect();
    assert!(!runs_cut(&runs, 8 * DAY), "the host had no more");
    runs.push(run("succeeded", json!({"startedAt": 8 * DAY})));
    assert!(runs_cut(&runs, 8 * DAY));
    runs.push(run("succeeded", json!({"startedAt": 6 * DAY})));
    assert!(!runs_cut(&runs, 8 * DAY));
}
