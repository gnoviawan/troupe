use serde_json::json;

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

fn id<'a>(row: &Row<'a>) -> &'a str {
    match row.what {
        What::Waiting(r) | What::Auto(r) | What::Answered(r) | What::Expired(r) => &r.request_id,
        What::Failed(run) | What::Done(run) => &run.run_id,
        What::Handed(handed) => &handed.first().id,
        What::Capped(capped) => &capped.turn.id,
        What::NotDone(turn) => &turn.id,
    }
}

fn ids<'a>(rows: &[Row<'a>]) -> Vec<&'a str> {
    rows.iter().map(id).collect()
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
    assert_eq!(ids(&rows), ["expired", "auto", "failed", "waits", "done", "answered"]);
}

#[test]
fn each_segment_lists_and_counts_its_own_rows() {
    let (requests, runs) = both();
    let rows = all(&requests, &runs, None);
    let listed = |filter| ids(&shown(&rows, filter));
    assert_eq!(listed(Filter::All).len(), 6);
    assert_eq!(listed(Filter::NeedsYou), ["waits"]);
    assert_eq!(listed(Filter::Sent), ["auto"]);
    assert_eq!(listed(Filter::Failed), ["failed"]);
    assert_eq!(Filter::ALL.map(|f| count(&rows, f)), [6, 1, 1, 1]);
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
    assert_eq!((listed.len(), id(&listed[0]), id(&listed[199])), (MAX_ROWS, "r0", "r199"));
}

#[test]
fn a_row_says_who_did_what() {
    let mut r = request("r", "leo", "pending", NOW);
    assert_eq!(What::Waiting(&r).title("Leo"), "Leo wants to send the reply to Pak Budi");
    assert_eq!(What::Auto(&r).title("Leo"), "Leo was allowed to send the reply to Pak Budi");
    assert_eq!(What::Answered(&r).title("Leo"), "You allowed Leo to send the reply to Pak Budi");
    r.answer.as_mut().expect("an answer").option_id = Some("no".into());
    assert_eq!(What::Answered(&r).title("Leo"), "You didn't allow Leo to send the reply to Pak Budi");
    r.title = "wants to post the promo".into();
    assert_eq!(What::Waiting(&r).title("Leo"), "Leo wants to post the promo");
    r.title = "Pak Budi asked why the order is late.".into();
    assert_eq!(What::Waiting(&r).title("Leo"), "Leo asks: Pak Budi asked why the order is late.");
    let failed = run("f", "leo", "failed", NOW);
    assert_eq!(What::Failed(&failed).title("Leo"), "Morning sweep didn't finish");
    assert_eq!(What::Expired(&r).title("Leo"), "Leo's request ran out: Pak Budi asked why the order is late.");
    r.title = "Send the reply".into();
    assert_eq!(What::Expired(&r).title("Leo"), "Leo's request to send the reply ran out");
    assert_eq!(What::Done(&failed).title("Leo"), "Leo · Morning sweep");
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
