//! One press on "Ask Mia to check" is one wish to look again, and the card says what became of it.

use client::ws::{Command, Output};
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use crate::crew_approval_guard_tests::{answers, look, wait};
use crate::crew_approvals_tests::requests_frame;
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];
const ASK: &str = "crew-approval-check-ask-perm-mia";
const AGAIN: &str = "crew-approval-check-again-perm-mia";
const LINE: &str = "crew-approval-result-perm-mia";

fn scene(make: fn(&mut State)) -> State {
    let mut s = State::default();
    make(&mut s);
    s
}

fn chat(make: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(scene(make), size);
    wait(&mut rt);
    rt
}

fn at(rt: &Runtime<State>, key: &str) -> ElementInfo {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The wishes that left: the call, its command id and the request.
fn asked(s: &State) -> Vec<(u64, Option<String>, Value)> {
    let sent = s.session.sync.sent.iter().filter_map(|c| match c {
        Command::RawCall { call, kind, payload, command_id, .. } if kind == "crew_request_check" => Some((*call, command_id.clone(), payload.clone())),
        _ => None,
    });
    sent.collect()
}

fn reply(rt: &mut Runtime<State>, result: Result<Option<Value>, WsError>) {
    let call = asked(&rt.state).last().expect("a wish left").0;
    rt.update(|s, _| s.apply(Output::Reply { call, result }));
    look(rt);
}

fn error(code: &str, message: &str) -> WsError {
    WsError { code: code.into(), message: message.into(), details: None }
}

/// The host's list after the no: the member was asked at `check`, and whether it got there.
fn answered(rt: &mut Runtime<State>, check: u64, follow_up: &str) {
    let now = crate::ids::now_ms() as u64;
    let entry = json!({
        "requestId": "perm-mia", "agentId": "assistant", "sessionId": "crew-mia", "memberId": "mia",
        "createdAt": now - 60_000, "kind": "other", "title": "Send the order to the roaster",
        "toolName": "mcp__gmail__send_email", "mcpServer": "gmail", "state": "answered", "resolvedAt": now,
        "options": [{"optionId": "reject", "name": "Reject", "kind": "reject_once"}],
        "answer": {"optionId": "reject", "at": now, "edited": false, "checkAt": check, "followUp": follow_up}
    });
    rt.update(|s, _| {
        s.session.chat.acp.pending_permissions.clear();
        s.rail.live.activity.replace(json!({"sessions": {}})).expect("nobody waits");
        s.apply(requests_frame(json!([entry])));
    });
    look(rt);
    look(rt);
}

fn label(rt: &Runtime<State>) -> String {
    at(rt, LINE).label.unwrap_or_default()
}

#[test]
fn the_button_stands_once_under_the_last_line_and_over_the_answers() {
    let places: [(fn(&mut State), &str, usize); 5] = [
        (crew::check_alike_scene, "perm-mia", 0),
        (crew::check_several_scene, "perm-mia", 2),
        (crew::check_many_scene, "perm-mia", 2),
        (crew::check_group_scene, "perm-raka", 0),
        (crew::check_today_scene, "perm-leo", 0),
    ];
    for (place, (make, id, last)) in places.into_iter().enumerate() {
        for size in SIZES {
            let rt = chat(make, size);
            let ask = format!("crew-approval-check-ask-{id}");
            let count = rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with("crew-approval-check-ask-"))).count();
            assert_eq!(count, 1, "place {place} at {size:?}");
            let (line, ask, yes) = (at(&rt, &format!("crew-approval-check-{last}-{id}")), at(&rt, &ask), at(&rt, &format!("crew-approval-send-{id}")));
            assert!(line.rect[1] + line.rect[3] <= ask.rect[1] && ask.rect[1] + ask.rect[3] <= yes.rect[1], "place {place} at {size:?}");
            assert!(size.0 > 400.0 || ask.rect[3] >= 44.0, "place {place}: a finger hits it");
        }
    }
}

#[test]
fn a_press_asks_once_and_answers_nothing_by_itself() {
    for size in SIZES {
        let mut rt = chat(crew::check_alike_scene, size);
        tap(&mut rt, ASK);
        tap(&mut rt, ASK);
        tap(&mut rt, "crew-approval-send-perm-mia");
        let sent = asked(&rt.state);
        assert_eq!(sent.iter().map(|(_, _, payload)| payload.clone()).collect::<Vec<_>>(), [json!({"requestId": "perm-mia"})], "{size:?}");
        assert!(sent[0].1.is_some(), "the computer knows the press again");
        assert!(answers(&rt.state).is_empty(), "the no is the computer's to give");
        reply(&mut rt, Ok(None));
        answered(&mut rt, 1, "queued");
        assert!(!present(&rt, ASK));
        assert!(label(&rt).starts_with("Not sent. Mia checks it."), "{size:?}");
        assert!(!present(&rt, AGAIN));
    }
}

#[test]
fn a_double_click_on_a_new_card_asks_nobody() {
    let mut rt = runtime_with(scene(crew::check_alike_scene), SIZES[1]);
    look(&mut rt);
    tap(&mut rt, ASK);
    tap(&mut rt, ASK);
    assert!(asked(&rt.state).is_empty());
}

#[test]
fn a_member_that_could_not_be_asked_is_asked_again_with_a_press() {
    for size in SIZES {
        let mut rt = chat(crew::check_alike_scene, size);
        tap(&mut rt, ASK);
        reply(&mut rt, Ok(None));
        answered(&mut rt, 1, "queued");
        answered(&mut rt, 1, "not_delivered");
        assert!(label(&rt).starts_with("Not sent. Mia couldn't be asked."), "{size:?}");
        assert_eq!(at(&rt, LINE).role, "alert");
        assert!(size.0 > 400.0 || at(&rt, AGAIN).rect[3] >= 44.0);
        tap(&mut rt, AGAIN);
        tap(&mut rt, AGAIN);
        let sent = asked(&rt.state);
        assert_eq!(sent.len(), 2, "{size:?}: one press, one more wish");
        assert!(sent[0].1 != sent[1].1, "which is not the first one again");
        reply(&mut rt, Ok(None));
        answered(&mut rt, 2, "queued");
        assert!(label(&rt).starts_with("Not sent. Mia checks it."), "{size:?}");
        // That it fails a second time is news again.
        answered(&mut rt, 2, "not_delivered");
        assert!(present(&rt, AGAIN), "{size:?}");
    }
}

#[test]
fn a_link_that_drops_asks_with_the_same_command() {
    let mut rt = chat(crew::check_alike_scene, SIZES[1]);
    let list = {
        let mut list = crate::crew_approvals_tests::ledger(&rt.state);
        list[0]["findings"] = json!([{"kind": "alike", "about": "to", "says": "New here."}]);
        list[0]["canCheck"] = json!(true);
        list
    };
    tap(&mut rt, ASK);
    reply(&mut rt, Err(error(CLOSED, "socket closed")));
    assert!(present(&rt, "crew-approval-lost-perm-mia"));
    tap(&mut rt, ASK);
    assert_eq!(asked(&rt.state).len(), 1, "not before the list");
    rt.update(|s, _| s.apply(requests_frame(list)));
    wait(&mut rt);
    tap(&mut rt, ASK);
    let sent = asked(&rt.state);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].1 == sent[1].1, "the computer may have had it");
}

#[test]
fn a_refused_wish_says_so_and_the_card_still_asks() {
    let mut rt = chat(crew::check_alike_scene, SIZES[1]);
    tap(&mut rt, ASK);
    reply(&mut rt, Err(error("internal", "")));
    assert_eq!(at(&rt, "crew-approval-error-perm-mia").text.as_deref(), Some("Could not ask for that. Try again."));
    wait(&mut rt);
    tap(&mut rt, ASK);
    assert_eq!(asked(&rt.state).len(), 2);
}

#[test]
fn nobody_offers_what_would_do_nothing() {
    type Change = fn(&mut State);
    let changes: [(&str, Change); 4] = [
        ("an older computer", |s| s.crew_ui.approvals.requests[0].can_check = false),
        ("a device that may only look", |s| s.crew_ui.approvals.view_only = true),
        ("a member who left", |s| s.crew.members.retain(|m| m.id != "mia")),
        ("another text is written", |s| s.crew_approval_edit_open("perm-mia")),
    ];
    for (why, change) in changes {
        for size in SIZES {
            let mut s = scene(crew::check_alike_scene);
            change(&mut s);
            let mut rt = runtime_with(s, size);
            wait(&mut rt);
            assert!(!present(&rt, ASK), "{why} at {size:?}");
            rt.update(|s, _| s.crew_approval_check("perm-mia"));
            assert!(asked(&rt.state).is_empty(), "{why} at {size:?}");
        }
    }
    let rt = chat(crew::check_older_host_scene, SIZES[1]);
    assert!(!present(&rt, ASK), "nothing looks wrong");
}

#[test]
fn a_second_try_that_is_refused_says_so() {
    let mut rt = chat(crew::check_alike_scene, SIZES[1]);
    answered(&mut rt, 1, "not_delivered");
    tap(&mut rt, AGAIN);
    reply(&mut rt, Err(error("VALIDATION_ERROR", "too old to ask again")));
    assert!(rt.state.toasts.visible().iter().any(|toast| toast.title == "Mia still couldn't be asked."));
    assert!(present(&rt, AGAIN), "the line stands as it was");
}

#[test]
fn a_member_who_left_is_not_asked_again() {
    let mut rt = chat(crew::check_alike_scene, SIZES[1]);
    answered(&mut rt, 1, "not_delivered");
    assert!(present(&rt, AGAIN));
    rt.update(|s, _| s.crew.members.retain(|m| m.id != "mia"));
    look(&mut rt);
    assert!(!present(&rt, AGAIN));
}

#[test]
fn after_a_look_the_line_says_so_and_offers_it_no_more() {
    let key = "crew-approval-looked-again-perm-mia";
    for size in SIZES {
        let rt = chat(crew::check_again_scene, size);
        assert_eq!(at(&rt, key).text.as_deref(), Some("Mia looked again and still uses it."));
        assert!(!present(&rt, ASK), "{size:?}");
        let (line, says) = (at(&rt, "crew-approval-check-0-perm-mia").rect, at(&rt, key).rect);
        assert!(line[1] + line[3] <= says[1] && says[1] + says[3] <= at(&rt, "crew-approval-send-perm-mia").rect[1], "{size:?}");
        assert!((line[0] - says[0]).abs() < 1.0, "{size:?}: under the words of the line");
        assert!(!present(&chat(crew::check_alike_scene, size), key));
    }
}

#[test]
fn the_card_on_today_asks_the_same() {
    for size in SIZES {
        let mut rt = chat(crew::check_today_scene, size);
        tap(&mut rt, "crew-approval-check-ask-perm-leo");
        assert_eq!(asked(&rt.state).iter().map(|(_, _, payload)| payload.clone()).collect::<Vec<_>>(), [json!({"requestId": "perm-leo"})]);
    }
}
