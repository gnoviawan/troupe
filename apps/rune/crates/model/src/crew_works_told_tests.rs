use serde_json::{Value, json};
use troupe_protocol::ws::CrewWork;

use super::{Stand, handed_on, how_far, oldest_first, reason, result, stand, title, wants};
use crate::crew_rooms::Turn;
use crate::crew_works::About;

const NOW: i64 = 1_766_966_460_000;

fn work(fields: &Value) -> CrewWork {
    let mut out = json!({
        "id": "beans", "rev": 5, "memberId": "bima", "chatId": "crew-bima", "turnId": "u1", "goal": "Five suppliers", "total": 5,
        "parts": [{"text": "Gayo", "done": true, "found": "seen"}, {"text": "Takengon", "done": true, "found": "unchecked"}, {"text": "Third", "done": false}],
        "state": "working", "phase": "round", "rounds": 3, "roundsMax": 10, "roundTurns": ["r1", "r2", "r3"], "workedMs": 0,
        "answers": [], "createdAt": 1,
    });
    for (key, value) in fields.as_object().expect("fields") {
        out[key] = value.clone();
    }
    serde_json::from_value(out).expect("a job")
}

fn stands(fields: Value) -> Stand {
    stand(&work(&fields), false, NOW)
}

#[test]
fn a_job_stands_in_one_place_at_a_time() {
    assert_eq!(stands(json!({"state": "offered"})), Stand::Quiet);
    assert_eq!(stands(json!({})), Stand::Works);
    assert_eq!(stands(json!({"phase": "free_place"})), Stand::Works);
    assert_eq!(stands(json!({"phase": "needs_you"})), Stand::Asks, "its request is counted already");
    assert_eq!(stands(json!({"state": "waiting", "nextAt": NOW + 5})), Stand::Later(NOW + 5));
    assert_eq!(stands(json!({"state": "waiting", "nextAt": NOW - 5})), Stand::Works, "it is about to begin");
    assert_eq!(stands(json!({"state": "halted", "why": "limit"})), Stand::NeedsYou);
    assert_eq!(stands(json!({"state": "handed_over", "answers": ["go_on"]})), Stand::NeedsYou, "a newer computer asks for something");
    assert_eq!(stands(json!({"state": "handed_over"})), Stand::Quiet);
    assert_eq!(stands(json!({"state": "ended", "why": "done"})), Stand::Done);
    assert_eq!(stands(json!({"state": "ended", "why": "stopped"})), Stand::Left);
    assert_eq!(stands(json!({"state": "ended", "why": "declined", "rounds": 0})), Stand::Quiet);
}

#[test]
fn a_pause_holds_up_the_next_round_and_not_the_one_that_runs() {
    let paused = |fields: Value| stand(&work(&fields), true, NOW);
    assert_eq!(paused(json!({})), Stand::Works);
    assert_eq!(paused(json!({"phase": null})), Stand::Paused);
    assert_eq!(paused(json!({"state": "waiting", "nextAt": NOW + 5})), Stand::Paused);
    assert_eq!(paused(json!({"state": "halted", "why": "limit"})), Stand::NeedsYou, "an answer is wanted all the same");
}

#[test]
fn a_job_that_stands_still_says_what_it_wants_and_why() {
    let about = About { name: "Bima", ai: None, paused: false, now: NOW, next: None };
    let asks = work(&json!({"state": "halted", "why": "asks", "said": "May I count roasters too?"}));
    assert_eq!((wants(&asks), reason(&asks, &about)), ("has a question about", "May I count roasters too?".to_owned()));
    let spent = work(&json!({"state": "halted", "why": "limit", "rounds": 10}));
    assert_eq!((wants(&spent), reason(&spent, &about)), ("needs your answer on", "10 rounds used. 2 of 5 so far.".to_owned()));
}

#[test]
fn a_job_says_how_far_it_is_and_what_nobody_checked() {
    assert_eq!(how_far(&work(&json!({}))), "“Five suppliers”, 2 of 5");
    assert_eq!(result(&work(&json!({"total": 2}))).as_deref(), Some("2 of 2 · 1 not checked"));
    let one = |found: &str| work(&json!({"parts": [{"text": "Gayo", "done": true, "found": found}], "total": 1}));
    assert_eq!(how_far(&one("seen")), "“Five suppliers”");
    assert_eq!((result(&one("seen")), result(&one("unchecked")).as_deref()), (None, Some("Not checked")));
}

#[test]
fn its_row_in_activity_says_where_it_stands() {
    let row = |at: Stand| title(&work(&json!({"why": "stuck"})), at, "Bima");
    assert_eq!(row(Stand::Works), "Bima is working on “Five suppliers”");
    assert_eq!(row(Stand::NeedsYou), "Bima is stuck on “Five suppliers”");
    assert_eq!(row(Stand::Done), "Bima finished “Five suppliers”");
    assert_eq!(row(Stand::Left), "“Five suppliers” didn't finish");
}

#[test]
fn what_a_round_handed_on_is_part_of_the_job_and_so_is_what_that_handed_on() {
    let turn = |id: &str, seq: i64, chat: &str, by: &str| -> Turn {
        serde_json::from_value(json!({
            "id": id, "seq": seq, "createdAt": seq, "cause": "handoff", "requestId": "m1", "memberId": "raka",
            "fromChatTurnId": chat, "fromTurnId": by,
        }))
        .expect("a turn")
    };
    // As the host lists them: newest first.
    let turns = [turn("deeper", 3, "crew-price", "price"), turn("price", 2, "r2", "g2"), turn("other", 1, "u7", "g1")];
    let ids: Vec<_> = handed_on(&oldest_first(&turns), &work(&json!({}))).into_iter().collect();
    assert_eq!(ids, ["deeper", "price"]);
}
