use serde_json::{Value, json};

use super::*;

const NOW: i64 = 30 * 24 * 3_600_000;
const HOUR: i64 = 3_600_000;

fn request(id: &str, member: &str, state: &str, at: i64) -> ApprovalRequest {
    serde_json::from_value(json!({
        "requestId": id, "memberId": member, "state": state, "createdAt": at, "title": "Send the reply to Pak Budi",
        "options": [
            {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
            {"optionId": "no", "name": "Reject", "kind": "reject_once"},
        ],
        "answer": {"optionId": "yes", "at": at},
        "resolvedAt": if state == "pending" { None } else { Some(at) },
    }))
    .expect("a request")
}

fn run(id: &str, member: &str, status: &str, at: i64) -> RoutineRun {
    serde_json::from_value(json!({
        "runId": id, "routineId": "sweep", "memberId": member, "routineName": "Morning sweep", "status": status,
        "scheduledFor": at, "startedAt": at, "finishedAt": at,
    }))
    .expect("a run")
}

fn ids<'a>(rows: &[Row<'a>]) -> Vec<&'a str> {
    rows.iter().map(Row::id).collect()
}

fn both() -> (Vec<ApprovalRequest>, Vec<RoutineRun>) {
    let requests = vec![
        request("waits", "mia", "pending", NOW - 4 * HOUR),
        request("auto", "leo", "auto_allowed", NOW - 2 * HOUR),
        request("answered", "mia", "answered", NOW - 6 * HOUR),
        request("expired", "mia", "expired", NOW - HOUR),
    ];
    let runs = vec![
        run("failed", "leo", "failed", NOW - 3 * HOUR),
        run("done", "mia", "succeeded", NOW - 5 * HOUR),
        run("skipped", "mia", "skipped", NOW - HOUR),
        run("running", "mia", "running", NOW),
    ];
    (requests, runs)
}

static NO_HAND_OFFS: HandOffs<'static> = HandOffs { handed: Vec::new(), capped: Vec::new(), failed: Vec::new() };

fn all<'a>(requests: &'a [ApprovalRequest], runs: &'a [RoutineRun], member: Option<&str>) -> Vec<Row<'a>> {
    // The test's requests outlive the closure's borrow, so the owner is looked up by id.
    feed(requests, runs, &NO_HAND_OFFS, NOW, member, |r| {
        requests.iter().find(|x| x.request_id == r.request_id).and_then(|x| x.member_id.as_deref())
    })
}

#[test]
fn requests_and_runs_make_one_list_newest_first() {
    let (requests, runs) = both();
    let rows = all(&requests, &runs, None);
    assert_eq!(ids(&rows), ["expired", "skipped", "auto", "failed", "waits", "done", "answered"]);
}

/// What a teammate answered for a group is the group's, not theirs.
#[test]
fn a_groups_run_is_in_everyones_list_only() {
    let mut team = run("team", "", "succeeded", NOW - HOUR);
    team.whose = Whose::Group("shop".into());
    let runs = [team, run("own", "mia", "succeeded", NOW - 2 * HOUR)];
    let rows = all(&[], &runs, None);
    assert_eq!(ids(&rows), ["team", "own"]);
    assert_eq!(rows[0].what.title("Shop team"), "Shop team finished “Morning sweep”");
    assert_eq!(days(&rows, |_| 0)[0].lines.len(), 2, "the same routine of two is no one line");
    assert_eq!(ids(&all(&[], &runs, Some("mia"))), ["own"]);
}

#[test]
fn each_segment_lists_and_counts_its_own_rows() {
    let (requests, runs) = both();
    let rows = all(&requests, &runs, None);
    let listed = |filter| ids(&shown(&rows, filter));
    assert_eq!(listed(Filter::All).len(), 7);
    assert_eq!(listed(Filter::NeedsYou), ["waits"]);
    assert_eq!(listed(Filter::Sent), ["auto"]);
    assert_eq!(listed(Filter::Failed), ["failed"], "a routine that never ran did not fail");
    assert_eq!(Filter::ALL.map(|f| count(&rows, f)), [7, 1, 1, 1]);
}

#[test]
fn what_never_ran_and_what_was_stopped_are_rows_that_did_not_fail() {
    let because = |id: &str, status: &str, reason: &str, at: i64| {
        let mut run = run(id, "leo", status, at);
        run.stop_reason = Some(reason.to_owned());
        run
    };
    let slept = because("slept", "skipped", "missed", NOW - HOUR);
    let runs = [
        run("stopped", "leo", "cancelled", NOW),
        slept.clone(),
        because("slept-too", "skipped", "missed", NOW - HOUR - 60_000),
        because("busy", "skipped", "member_busy", NOW - HOUR - 120_000),
        because("paused", "skipped", "paused", NOW - 2 * HOUR),
        run("going", "leo", "running", NOW - 3 * HOUR),
    ];
    let rows = all(&[], &runs, None);
    assert_eq!(ids(&rows), ["stopped", "slept", "slept-too", "busy"]);
    assert_eq!(count(&rows, Filter::Failed), 0);
    assert_eq!(rows[0].what.title("Leo"), "“Morning sweep” didn't finish");
    assert_eq!(rows[1].what.title("Leo"), "“Morning sweep” didn't run");
    assert_eq!(slept.line("Leo", |_| String::new()), "Skipped, your computer was asleep");
    // The same reason within an hour is one line, another reason is not.
    let lines = days(&rows, |_| 0).remove(0).lines;
    assert_eq!(lines.iter().map(|line| line.rows().len()).collect::<Vec<_>>(), [1, 2, 1]);
}

#[test]
fn one_member_keeps_only_their_rows() {
    let (requests, runs) = both();
    assert_eq!(ids(&all(&requests, &runs, Some("leo"))), ["auto", "failed"]);
}

#[test]
fn a_code_chats_requests_are_not_the_crews() {
    let of_no_member = |id: &str, state: &str| {
        let mut r = request(id, "", state, NOW - HOUR);
        r.member_id = None;
        r
    };
    let mut requests: Vec<ApprovalRequest> =
        ["pending", "auto_allowed", "answered", "expired"].map(|state| of_no_member(state, state)).into();
    requests.push(of_no_member("home", "pending"));
    requests.push(request("left", "gone", "pending", NOW - HOUR));
    // "home" came from a member's own chat, and "left" names one who is not on the crew now.
    let feed = |member| feed(&requests, &[], &NO_HAND_OFFS, NOW, member, |r| (r.request_id == "home").then_some("mia"));
    let rows = feed(None);
    assert_eq!(ids(&rows), ["home", "left"]);
    assert_eq!(Filter::ALL.map(|f| count(&rows, f)), [2, 2, 0, 0]);
    assert_eq!(ids(&feed(Some("mia"))), ["home"]);
}

#[test]
fn a_full_list_of_requests_is_cut_unless_it_reaches_past_the_week() {
    let resolved = |n: i64| -> Vec<ApprovalRequest> {
        (0..n).map(|i| request(&format!("r{i}"), "mia", "answered", NOW - i)).collect()
    };
    assert!(requests_cut(&resolved(50), NOW));
    let mut fewer = resolved(49);
    fewer.push(request("waits", "mia", "pending", NOW));
    assert!(!requests_cut(&fewer, NOW), "what waits is always listed");
    fewer.push(request("old", "mia", "answered", NOW - KEEP_MS - 1));
    assert!(!requests_cut(&fewer, NOW), "nothing newer than the oldest is missing");
}

#[test]
fn the_feed_ends_after_seven_days_but_what_waits_stays() {
    let old = NOW - KEEP_MS - 1;
    let requests = [request("waits", "mia", "pending", old), request("answered", "mia", "answered", old)];
    let runs = [run("old", "mia", "succeeded", old), run("edge", "mia", "succeeded", NOW - KEEP_MS)];
    assert_eq!(ids(&all(&requests, &runs, None)), ["edge", "waits"]);
}

#[test]
fn a_long_feed_shows_its_newest_200_rows() {
    let runs: Vec<RoutineRun> = (0..250).map(|n| run(&format!("r{n}"), "mia", "succeeded", NOW - n)).collect();
    let rows = all(&[], &runs, None);
    let listed = shown(&rows, Filter::All);
    assert_eq!((listed.len(), listed[0].id(), listed[199].id()), (MAX_ROWS, "r0", "r199"));
}

#[test]
fn a_row_says_who_did_what() {
    let mut r = request("r", "leo", "pending", NOW);
    assert_eq!(What::Waiting(&r).title("Leo"), "Leo wants to send the reply to Pak Budi");
    assert_eq!(What::Auto(&r).title("Leo"), "Leo was allowed to send the reply to Pak Budi");
    assert_eq!(What::Answered(&r).title("Leo"), "You allowed Leo to send the reply to Pak Budi");
    r.answer.as_mut().expect("an answer").option_id = Some("no".into());
    assert_eq!(What::Answered(&r).title("Leo"), "You didn't allow Leo to send the reply to Pak Budi");
    r.answer.as_mut().expect("an answer").check_at = Some(1);
    assert_eq!(What::Answered(&r).title("Leo"), "You asked Leo to check: Send the reply to Pak Budi");
    r.answer.as_mut().expect("an answer").check_at = None;
    r.title = "wants to post the promo".into();
    assert_eq!(What::Waiting(&r).title("Leo"), "Leo wants to post the promo");
    r.title = "Pak Budi asked why the order is late.".into();
    assert_eq!(What::Waiting(&r).title("Leo"), "Leo asks: Pak Budi asked why the order is late.");
    let failed = run("f", "leo", "failed", NOW);
    assert_eq!(What::Failed(&failed).title("Leo"), "“Morning sweep” didn't finish");
    assert_eq!(What::Expired(&r).title("Leo"), "Leo's request ran out: Pak Budi asked why the order is late.");
    r.title = "Send the reply".into();
    assert_eq!(What::Expired(&r).title("Leo"), "Leo's request to send the reply ran out");
    assert_eq!(What::Done(&failed).title("Leo"), "Leo finished “Morning sweep”");
}

#[test]
fn hand_offs_are_rows_of_who_asked_and_of_who_did_it() {
    let turn = |id: &str, member: &str, state: &str, cause: &str, at: i64| {
        json!({"id": id, "seq": at, "memberId": member, "memberName": member, "fromTurnId": "t0", "fromMemberId": "nina",
            "fromMemberName": "Nina", "cause": cause, "title": "Weekend promo", "state": state, "createdAt": at,
            "startedAt": at, "finishedAt": at + 1})
    };
    let mut cap = turn("cap", "nina", "done", "cap", NOW - HOUR);
    cap["fromMemberId"] = json!(null);
    let turns = crate::crew_handoffs::parse(&json!({"turns": [
        cap,
        turn("raka", "raka", "failed", "handoff", NOW - 2 * HOUR),
        turn("bima", "bima", "done", "handoff", NOW - 3 * HOUR),
        turn("old", "bima", "failed", "handoff", NOW - KEEP_MS - 9),
    ]}));
    let hand_offs = HandOffs::of(&turns[..3], |_| None);
    let runs = [run("done", "mia", "succeeded", NOW - 4 * HOUR)];
    let rows = |member| feed(&[], &runs, &hand_offs, NOW, member, |_| None);
    assert_eq!(ids(&rows(None)), ["cap", "raka", "bima", "done"], "the failed one, then the turn it is part of");
    assert_eq!(ids(&rows(Some("bima"))), ["bima"]);
    assert_eq!(ids(&rows(Some("nina"))), ["cap", "raka", "bima"]);
    assert_eq!(ids(&shown(&rows(None), Filter::Failed)), ["raka"]);
    let old = HandOffs::of(&turns[3..], |_| None);
    assert!(feed(&[], &[], &old, NOW, None, |_| None).is_empty(), "older than the feed");
}

#[test]
fn a_routine_without_a_name_still_reads_as_a_sentence() {
    let mut nameless = run("n", "leo", "failed", NOW);
    nameless.routine_name = "  ".into();
    assert_eq!(What::Failed(&nameless).title("Leo"), "A routine didn't finish");
    assert_eq!(What::Done(&nameless).title("Leo"), "Leo finished a routine");
}

#[test]
fn a_search_finds_all_its_words_in_any_of_the_texts() {
    let texts = ["Leo finished “Morning sweep”", "42 emails, 1 needs you"];
    assert!(matches("MORNING emails", &texts));
    assert!(matches("  leo ", &texts) && matches("", &texts));
    assert!(!matches("morning invoices", &texts), "one word is nowhere");
}

const DAY: i64 = 24 * HOUR;

fn by_day<'a>(rows: &[Row<'a>]) -> Vec<(i64, Vec<Vec<&'a str>>)> {
    let days = days(rows, |at| at.div_euclid(DAY) * DAY);
    days.iter().map(|day| ((day.start - NOW) / DAY, day.lines.iter().map(|line| ids(line.rows())).collect())).collect()
}

#[test]
fn rows_stand_under_their_day() {
    let runs = [
        run("a", "mia", "succeeded", NOW + 9 * HOUR),
        run("b", "mia", "failed", NOW),
        run("c", "mia", "failed", NOW - 1),
        run("d", "mia", "succeeded", NOW - 3 * DAY),
    ];
    let rows = all(&[], &runs, None);
    assert_eq!(by_day(&rows), [(0, vec![vec!["a"], vec!["b"]]), (-1, vec![vec!["c"]]), (-3, vec![vec!["d"]])]);
}

#[test]
fn equal_rows_of_one_hour_are_one_line_also_with_others_between() {
    let at = NOW + 9 * HOUR;
    let mut other = run("other", "mia", "succeeded", at - 2);
    other.routine_id = "invoices".into();
    let runs = [
        run("5", "mia", "succeeded", at),
        run("4", "mia", "succeeded", at - 1),
        other,
        run("leos", "leo", "succeeded", at - 3),
        run("failed", "mia", "failed", at - 4),
        run("3", "mia", "succeeded", at - HOUR + 1),
        run("2", "mia", "succeeded", at - HOUR),
    ];
    let rows = all(&[], &runs, None);
    let expected = vec![vec!["5", "4", "3"], vec!["other"], vec!["leos"], vec!["failed"], vec!["2"]];
    assert_eq!(by_day(&rows), [(0, expected)]);
    let one_day = days(&rows, |_| 0);
    let line = &one_day[0].lines[0];
    assert_eq!((line.newest().id(), line.id()), ("5", "3"), "the oldest one names it");
}

#[test]
fn what_a_person_decided_is_never_only_a_count() {
    let at = NOW + 9 * HOUR;
    let requests = ["pending", "pending", "answered", "answered", "auto_allowed", "auto_allowed"];
    let requests: Vec<ApprovalRequest> =
        requests.iter().enumerate().map(|(n, state)| request(&format!("{state}{n}"), "leo", state, at - n as i64)).collect();
    let rows = all(&requests, &[], None);
    let lines: Vec<usize> = days(&rows, |_| 0)[0].lines.iter().map(|line| line.rows().len()).collect();
    assert_eq!(lines, [1, 1, 1, 1, 2]);
}

fn job(id: &str, fields: &Value) -> CrewWork {
    let mut out = json!({
        "id": id, "rev": 1, "memberId": "bima", "chatId": "crew-bima", "turnId": "u1", "goal": "Five suppliers", "parts": [],
        "state": "working", "phase": "round", "rounds": 2, "roundsMax": 10, "roundTurns": ["crew-r1", "crew-r2"], "workedMs": 0,
        "answers": [], "createdAt": NOW - 9 * HOUR,
    });
    for (key, value) in fields.as_object().expect("fields") {
        out[key] = value.clone();
    }
    serde_json::from_value(out).expect("a job")
}

/// Bima hands a part on in the round `round`.
fn part(id: &str, round: &str, at: i64) -> Turn {
    serde_json::from_value(json!({
        "id": id, "seq": at, "createdAt": at, "finishedAt": at, "cause": "handoff", "state": "done", "requestId": "m1",
        "memberId": "raka", "memberName": "Raka", "fromMemberId": "bima", "fromMemberName": "Bima", "fromTurnId": round,
        "fromChatTurnId": format!("crew-{round}"),
    }))
    .expect("a turn")
}

#[test]
fn a_job_is_one_row_however_many_rounds_it_took() {
    let turns = [part("other", "t9", NOW - HOUR), part("two", "r2", NOW - 2 * HOUR), part("one", "r1", NOW - 3 * HOUR)];
    let hand_offs = HandOffs::of(&turns, |_| None);
    let runs = [run("first", "bima", "succeeded", NOW - 8 * HOUR)];
    let feed = || feed(&[], &runs, &hand_offs, NOW, None, |_| None);
    let listed = |work: &CrewWork, stand: Stand| {
        let rows = with_jobs(feed(), &[(work, stand)], &turns, NOW);
        ids(&rows).into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let work = job("job", &json!({"turnId": "routine-first"}));
    assert_eq!(listed(&work, Stand::Works), ["other", "job"], "no run it began in, and no part of a round");
    let ended = job("job", &json!({"turnId": "routine-first", "endedAt": NOW - HOUR / 2}));
    assert_eq!(listed(&ended, Stand::Done), ["job", "other"], "it moves to its end");
    assert_eq!(listed(&work, Stand::Quiet), ["other", "two", "one", "first"], "an offer has no row");
}

#[test]
fn an_open_job_stays_in_the_feed_and_an_ended_one_goes_after_seven_days() {
    let old = job("old", &json!({"createdAt": 5, "endedAt": 6}));
    let of = |stand: Stand| with_jobs(Vec::new(), &[(&old, stand)], &[], NOW).len();
    assert_eq!((of(Stand::NeedsYou), of(Stand::Done)), (1, 0));
}

#[test]
fn a_job_is_in_the_segment_of_what_it_waits_for() {
    let failed = job("job", &json!({"state": "halted", "why": "failed"}));
    let takes = |stand: Stand| Filter::ALL.map(|filter| filter.takes(&Row { at: 1, what: What::Job(&failed, stand) }));
    assert_eq!(takes(Stand::NeedsYou), [true, true, false, true]);
    assert_eq!(takes(Stand::Asks), [true, false, false, false], "the request it waits for has its own row");
}
