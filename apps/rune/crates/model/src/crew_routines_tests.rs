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
    assert_eq!(news, [(Whose::Member("leo".into()), "fresh".to_owned())]);
    assert_eq!(routines.get("a").map(|r| r.unseen_failures), Some(1));
    assert!(routines.get("old").is_none(), "a routine missing from the frame is gone");
}

fn of_group(id: &str, group: &str) -> Value {
    let mut out = routine(id, "");
    out.as_object_mut().expect("a routine").remove("memberId");
    out["groupId"] = json!(group);
    out
}

#[test]
fn a_groups_routines_come_beside_the_teammates() {
    let mut routines = Routines::default();
    let mut plan = of_group("plan", "shop");
    plan["answers"] = json!("raka");
    let own = [routine("a", "mia")];
    routines.replace(&json!({"routines": own, "groupRoutines": [plan]})).expect("a frame");
    assert!(routines.for_groups());
    let plan = routines.get("plan").expect("the group's");
    assert_eq!((plan.whose.group(), plan.whose.member(), plan.answers.as_deref()), (Some("shop"), None, Some("raka")));
    assert_eq!((routines.of("mia").len(), routines.of_group("shop").len(), routines.of_group("mia").len()), (1, 1, 0));

    let mut asks = of_group("asks", "shop");
    asks["proposed"] = json!(true);
    let news = routines.replace(&json!({"routines": own, "groupRoutines": [asks]})).expect("a frame");
    assert_eq!(news, [(Whose::Group("shop".into()), "asks".to_owned())]);
}

/// An older host leaves the key out. One that has it and no routine in it can take the first.
#[test]
fn a_host_says_whether_it_has_routines_for_groups() {
    let mut routines = list(&[routine("a", "mia")]);
    assert!(!routines.for_groups());
    routines.replace(&json!({"routines": [], "groupRoutines": []})).expect("a frame");
    assert!(routines.for_groups());
}

#[test]
fn a_run_of_a_group_names_the_group_and_why_it_did_not_go() {
    let runs = parse_runs(&json!({"runs": [
        {"runId": "r", "routineId": "plan", "groupId": "shop", "status": "skipped", "stopReason": "archived"},
        {"runId": "q", "routineId": "plan", "groupId": "shop", "status": "failed", "stopReason": "nobody_answers"},
    ]}));
    let lines: Vec<String> = runs.iter().map(|run| run.line("Shop team", |_| String::new())).collect();
    assert_eq!(lines, ["Archived, didn't run", "Nobody answers in Shop team"]);
    assert_eq!(runs[0].whose, Whose::Group("shop".into()));
    assert_eq!(runs[0].whose.on_wire(), ("groupId", "shop"));
}

/// The teammate who worked is meant and not the group, which has no AI and leaves no crew.
#[test]
fn a_failed_run_of_a_group_speaks_of_the_teammate() {
    let failed = |reason: &str, member| {
        run("failed", json!({"stopReason": reason})).line(Who::Group { group: "Shop team", member }, |_| String::new())
    };
    for (reason, named, nameless) in [
        ("member_gone", "Nina isn't on the crew any more", "The teammate isn't on the crew any more"),
        ("agent_not_installed", "Nina's AI isn't installed", "The teammate's AI isn't installed"),
        ("agent_did_not_start", "Nina's AI didn't start", "The teammate's AI didn't start"),
        ("chat_did_not_open", "Nina's chat didn't open", "The teammate's chat didn't open"),
        ("turn_failed", "Nina couldn't finish it", "The teammate couldn't finish it"),
        ("account_move_failed", "Nina couldn't go on after an account change", "The teammate couldn't go on after an account change"),
        ("cannot_ask_first", "Not sent, Nina's AI can't ask you first", "Not sent, the teammate's AI can't ask you first"),
        ("member_busy", "Waited a whole day and never started", "Waited a whole day and never started"),
        ("nobody_answers", "Nobody answers in Shop team", "Nobody answers in Shop team"),
    ] {
        assert_eq!((failed(reason, Some("Nina")).as_str(), failed(reason, None).as_str()), (named, nameless));
    }
}

#[test]
fn a_routine_that_cannot_be_read_costs_only_itself() {
    let mut whose = routine("whose", "mia");
    whose.as_object_mut().expect("a routine").remove("memberId");
    let mut odd = of_group("odd", "shop");
    odd["revision"] = json!("four");
    let mut routines = list(&[whose, routine("a", "mia")]);
    let news = routines.replace(&json!({
        "routines": [json!("no routine"), routine("a", "mia")], "groupRoutines": [odd, of_group("plan", "shop")],
    }));
    assert!(news.expect("a frame").is_empty());
    let ids: Vec<_> = routines.all().iter().map(|routine| routine.id.as_str()).collect();
    assert_eq!((ids.as_slice(), routines.left_out), (["a", "plan"].as_slice(), 2));
    assert!(routines.for_groups() && routines.status == Status::Ready);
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
fn coming_up_has_each_routine_once_with_its_next_slot() {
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
    let next = |held: fn(&CrewRoutine, i64) -> bool| -> Vec<i64> {
        routines.coming_up(10, 3, held).into_iter().map(|(at, _)| at).collect()
    };
    assert_eq!(next(|_, _| false), [20, 30]);
    assert_eq!(next(|_, at| at < 30), [30, 40], "the crew is paused until then");
    assert!(next(|routine, _| routine.whose.member() == Some("mia")).is_empty());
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
        ("missed", "Skipped, your computer was asleep"),
        ("still_working", "Still working after 2 hours"),
        ("member_gone", "Mia isn't on the crew any more"),
        ("host_stopped", "Troupe stopped mid-run"),
        ("stranded", "Troupe stopped mid-run"),
        ("turn_failed", "Mia couldn't finish it"),
        ("went_in_circles", "Mia went round in circles"),
        ("chat_unavailable", "Mia's chat didn't open"),
        ("agent_did_not_start", "Mia's AI didn't start"),
        ("routines_unavailable", "Routines weren't running on your computer"),
        ("not_a_routine", "It was changed outside Crew"),
        ("overlap", "Still running from last time"),
        ("cannot_ask_first", "Not sent, Mia's AI can't ask you first"),
        ("account_move_failed", "Mia couldn't go on after an account change"),
        ("node exploded", "Didn't finish"),
    ] {
        assert_eq!(reason_words(reason, "Mia"), words);
    }
    assert_eq!(run("failed", json!({})).line("Mia", |_| String::new()), "Didn't finish");
    assert_eq!(run("cancelled", json!({})).line("Mia", |_| String::new()), "Stopped by you");
}

#[test]
fn every_app_problem_has_words_and_the_right_button_with_and_without_a_name() {
    use Remedy::{Edit, SignIn, Wait};
    for (code, named, nameless, remedy) in [
        ("app_sign_in_needed", "Shop: beans needs you to sign in", "An app needs you to sign in", SignIn),
        ("app_unavailable", "Shop: beans didn't answer", "An app didn't answer", Wait),
        ("app_not_connected", "Mia no longer has this app", "Mia no longer has this app", Edit),
        ("app_tool_missing", "Shop: beans no longer offers this check", "An app no longer offers this check", Edit),
        ("app_tool_not_read_only", "Troupe can't check Shop: beans safely", "Troupe can't check an app safely", Edit),
        ("app_check_failed", "Couldn't read what's new in Shop: beans", "Couldn't read what's new in an app", Edit),
        ("app_items_invalid", "Couldn't read what's new in Shop: beans", "Couldn't read what's new in an app", Edit),
        ("app_items_too_many", "Shop: beans lists too much at once", "An app lists too much at once", Edit),
        ("app_moved_away", "Couldn't check Shop: beans", "Couldn't check an app", Wait),
    ] {
        for (reason, app, words) in [
            (format!("{code}: Shop: beans"), Some("Shop: beans"), named),
            (code.to_owned(), None, nameless),
            (format!("{code}: "), None, nameless),
        ] {
            assert_eq!(reason_words(&reason, "Mia"), words, "{reason}");
            let failed = run("failed", json!({ "stopReason": reason }));
            let problem = failed.app_problem().expect("an app problem");
            assert_eq!((problem.app, problem.remedy()), (app, remedy), "{reason}");
            assert_eq!(failed.line("Mia", |_| String::new()), words);
        }
    }
    assert_eq!(run("failed", json!({"stopReason": "missed"})).app_problem(), None);
    assert_eq!(run("succeeded", json!({"stopReason": "app_unavailable: Gmail"})).app_problem(), None);
}

#[test]
fn an_event_run_says_how_much_was_new_and_is_never_late() {
    let of = |count: Value| {
        let extra = json!({"trigger": "event", "eventCount": count, "startedAt": LATE_MS * 2, "summary": "Answered"});
        run("succeeded", extra)
    };
    for (count, words) in [(json!(3), "Answered · 3 new items"), (json!(1), "Answered · 1 new item"), (json!(0), "Answered")] {
        let run = of(count);
        assert!(!run.late());
        assert_eq!(run.with_items(run.line("Mia", |_| String::new())), words);
    }
}

#[test]
fn records_of_a_host_without_event_facts_still_read() {
    let old: CrewRoutine = serde_json::from_value(routine("a", "mia")).expect("a routine");
    assert_eq!((old.events_today, old.failing, old.next_run_at), (None, None, None));
    assert!(!old.is_failing());
    let mut new = routine("a", "mia");
    new["when"] = json!({"kind": "app_items", "server_id": "mail"});
    new["eventsToday"] = json!(6);
    new["failing"] = json!(true);
    new["nextRunAt"] = json!(9);
    let new: CrewRoutine = serde_json::from_value(new).expect("a routine");
    assert_eq!((new.events_today, new.failing, new.next_run_at), (Some(6), Some(true), Some(9)));
    assert!(new.is_failing());
    assert_eq!(new.app_id(), Some("mail"));
    assert_eq!(run("succeeded", json!({})).event_count, None);
    let bare = json!({"runId": "r", "routineId": "a", "memberId": "mia", "status": "succeeded"});
    assert_eq!(serde_json::from_value::<RoutineRun>(bare).expect("a run").trigger, Trigger::Scheduled);
    assert_eq!(run("succeeded", json!({"trigger": "a_later_one"})).trigger, Trigger::Unknown);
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
    assert_eq!(name_from(", then sort the inbox"), "then sort the inbox");
    assert_eq!(name_from("\n - Sort the inbox"), "Sort the inbox");
    assert_eq!(name_from("Mail"), "Mail");
    assert_eq!(name_from("!!"), "!!");
    assert_eq!(name_from(" \n\t"), "");
}

#[test]
fn the_name_of_a_long_routine_ends_where_its_words_do_or_says_that_it_goes_on() {
    for (message, name) in [
        ("Total this month's sales and list the unpaid invoices.", "Total this month's sales and list the unpaid…"),
        ("Every Monday, prepare a list of what we have to order for the shop", "Every Monday, prepare a list of what we have to…"),
        ("Answer the new reviews, but do not post anything before I have read it", "Answer the new reviews, but do not post…"),
        ("Balas semua ulasan baru, tapi jangan kirim apa pun sebelum saya setuju", "Balas semua ulasan baru, tapi jangan kirim apa…"),
        ("Read the reviews. Then write an answer to each one that has none.", "Read the reviews"),
        ("Is there new stock today? Tell me which of the shelves has room for it.", "Is there new stock today?"),
        ("Ask Mr. Budi Santoso how many of the 1,000 boxes came before 08:00", "Ask Mr. Budi Santoso how many of the 1,000…"),
        ("Rapikan semua email baru di kotak masuk toko setiap pagi sebelum buka", "Rapikan semua email baru di kotak masuk toko…"),
        ("整理收件箱里的新邮件，告诉我哪些需要回复，然后把发票放进文件夹里，再告诉我一共有多少封需要今天处理的邮件", "整理收件箱里的新邮件，告诉我哪些需要回复，然后把发票放进文件夹里，再告诉我一共有多少封需要今天…"),
    ] {
        assert_eq!(name_from(message), name);
    }
    assert_eq!(name_from(&"x".repeat(500)), format!("{}…", "x".repeat(47)));
    assert_eq!(name_from(&"é".repeat(500)), format!("{}…", "é".repeat(47)));
}

#[test]
fn the_host_takes_every_name_a_message_gives() {
    let words = ["", "a", ",", ".", "，", "Sort", "the", "\n", "\t", "\u{1}", "and", "x".repeat(60).as_str(), "早上好"].map(str::to_owned);
    for a in &words {
        for b in &words {
            for by in ["", " "] {
                let message = [a, b, a, b, a, b, a, b, a, b, a, b].map(String::as_str).join(by);
                let name = name_from(&message);
                let blank = message.chars().all(|c| c.is_whitespace() || c.is_control());
                assert_eq!(name.is_empty(), blank, "{message:?} gives {name:?}");
                assert!(name == name.trim() && !name.chars().any(char::is_control), "{message:?} gives {name:?}");
                assert!(name.chars().count() <= MAX_NAME_CHARS, "{message:?} gives {name:?}");
            }
        }
    }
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

#[test]
fn where_it_was_suggested_is_read_and_a_strange_place_hides_no_routine() {
    let list = |from: Value| {
        let mut routine = json!({"id": "a", "memberId": "mia", "name": "Sweep", "proposed": true});
        routine["from"] = from;
        let mut out = Routines::default();
        out.replace(&json!({"routines": [routine]})).expect("a list");
        out.get("a").expect("the routine").from.clone()
    };
    let read = list(json!({"by": "member", "at": 5, "chatId": "c", "turnId": "t", "place": {"kind": "personal"}}));
    assert_eq!(read.and_then(|from| from.turn_id).as_deref(), Some("t"));
    assert_eq!(list(json!({"by": "a robot", "at": 5})), None);
    assert_eq!(list(Value::Null), None);
}
