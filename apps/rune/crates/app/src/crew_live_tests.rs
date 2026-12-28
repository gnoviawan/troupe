//! An answer in a group while it is written: it grows where it stands, the stored one takes its
//! place, and nothing says that more comes when that is not known.

use client::link::Status;
use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::crew_rooms_tests::{at_end, rect, rest, room_delta, says, scene, turn, update, update_in_place};
use crate::tests::{present, runtime_with};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const ANSWER: &str = "Here is what is missing:\n\n- **Two** bags of beans\n- one box of filters";
const TURN: &str = "crew-group-turn-t-1";
const WORDS: &str = "md-t-1";

fn state(entries: &[Value], live: &Value) -> Output {
    let state = json!({"groupId": "shop-team", "entries": entries, "hasMore": false, "live": live});
    Output::WatchState { watch: WsWatchName::Crew, scope: "group:shop-team".into(), state }
}

fn words(turn: &str, from: usize, text: &str) -> Output {
    let live = json!([{"turnId": turn, "from": from, "text": text}]);
    let delta = json!({"groupId": "shop-team", "entries": [], "live": live});
    Output::WatchDelta { watch: WsWatchName::Crew, scope: "group:shop-team".into(), delta }
}

/// Raka works in the group, below `before`.
fn works(before: Vec<Value>, size: (f32, f32)) -> Runtime<State> {
    let mut s = scene(crew::group_empty_scene);
    s.session.status = Status::Live;
    let mut entries = before;
    entries.push(turn("t-1", 900, &json!({"createdAt": 900, "startedAt": 900})));
    s.apply(state(&entries, &json!([])));
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

/// The end of Raka's turn, `fields` say how.
fn ended(fields: &Value) -> Output {
    let mut end = turn("t-1", 901, &json!({"createdAt": 900, "startedAt": 900, "finishedAt": 950}));
    for (key, value) in fields.as_object().expect("fields") {
        end[key] = value.clone();
    }
    room_delta(&json!([end]))
}

fn notes() -> Vec<Value> {
    let note = |n: i64| json!({"kind": "message", "id": format!("m-{n}"), "seq": n, "rev": n, "at": n, "text": format!("Note {n}\nabout the order."), "mentions": []});
    (1..=50).map(note).collect()
}

fn count(rt: &Runtime<State>, words: &str) -> usize {
    let has = |text: &str| text.contains(words);
    rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref().is_some_and(has)).count()
}

fn is_near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1.0)
}

#[test]
fn an_answer_grows_and_the_stored_one_takes_its_place() {
    for size in [DESKTOP, PHONE] {
        // With room below it, and at the end of a long talk.
        for before in [vec![], notes()] {
            let mut rt = works(before, size);
            assert!(says(&rt, "Raka is working…"));
            let start = ANSWER.find("bags").expect("bags");
            update(&mut rt, |s| s.apply(words("t-1", 0, &ANSWER[..start])));
            assert!(says(&rt, "Here is what is missing:") && says(&rt, "writing…"));
            assert!(!says(&rt, "Raka is working…"), "one line says it");
            let first = rect(&rt, WORDS);
            update(&mut rt, |s| s.apply(words("t-1", start, &ANSWER[start..])));
            let grown = rect(&rt, WORDS);
            assert!((grown[0] - first[0]).abs() < 0.5 && (grown[2] - first[2]).abs() < 0.5);

            update(&mut rt, |s| s.apply(ended(&json!({"state": "done", "text": ANSWER}))));
            let stored = rect(&rt, WORDS);
            assert!(is_near(grown, stored), "{grown:?} then {stored:?} at {size:?}");
            assert_eq!(count(&rt, "bags of beans"), 1);
            assert!(!says(&rt, "writing…"));
        }
    }
}

#[test]
fn a_tool_call_takes_the_words_away_and_the_next_ones_start_over() {
    let mut rt = works(vec![], DESKTOP);
    update(&mut rt, |s| s.apply(words("t-1", 0, "Let me look. ")));
    update(&mut rt, |s| s.apply(words("t-1", 0, "")));
    assert!(!says(&rt, "Let me look") && says(&rt, "Raka is working…"));
    update(&mut rt, |s| s.apply(words("t-1", 0, "Two bags. ")));
    assert!(says(&rt, "Two bags") && !says(&rt, "Let me look"));
}

#[test]
fn no_words_stay_when_the_turn_ends_without_an_answer() {
    let stopped = ended(&json!({"state": "stopped"}));
    let failed = ended(&json!({"state": "failed", "reason": "turn_failed"}));
    let delta = json!({"groupId": "shop-team", "entries": [], "removed": ["t-1"]});
    let gone = Output::WatchDelta { watch: WsWatchName::Crew, scope: "group:shop-team".into(), delta };
    for end in [stopped, failed, gone] {
        let mut rt = works(vec![], DESKTOP);
        update(&mut rt, |s| s.apply(words("t-1", 0, "Two bags ")));
        assert!(says(&rt, "Two bags"));
        update(&mut rt, |s| s.apply(end));
        assert!(!says(&rt, "Two bags") && !says(&rt, "writing…"));
        // Words that were on their way do not bring it back.
        update(&mut rt, |s| s.apply(words("t-1", 0, "Two bags of ")));
        assert!(!says(&rt, "Two bags") && !says(&rt, "writing…"));
    }
}

#[test]
fn without_a_link_nothing_says_that_more_is_written() {
    let mut rt = works(vec![], DESKTOP);
    update(&mut rt, |s| s.apply(words("t-1", 0, "Two bags ")));
    update(&mut rt, |s| s.session.status = Status::HostOffline);
    assert!(says(&rt, "Two bags") && says(&rt, "the words so far") && !says(&rt, "writing…"));
    // The new link is there, and the group's state is not yet.
    update(&mut rt, |s| {
        s.crew_ui.rooms.relink();
        s.session.status = Status::Live;
    });
    assert!(says(&rt, "the words so far") && !says(&rt, "writing…"));

    let runs = turn("t-1", 900, &json!({"createdAt": 900, "startedAt": 900}));
    let live = json!([{"turnId": "t-1", "text": "Two bags of beans "}]);
    update(&mut rt, |s| s.apply(state(&[runs], &live)));
    assert!(says(&rt, "Two bags of beans") && says(&rt, "writing…"));
    assert_eq!(count(&rt, "Two bags"), 1);
}

/// It ended while the link was away.
#[test]
fn a_new_link_with_the_stored_answer_shows_it_once() {
    let mut rt = works(vec![], DESKTOP);
    update(&mut rt, |s| s.apply(words("t-1", 0, "Two bags ")));
    update(&mut rt, |s| s.crew_ui.rooms.relink());
    let done = turn("t-1", 901, &json!({"state": "done", "text": "Two bags are missing.", "startedAt": 900, "finishedAt": 950}));
    update(&mut rt, |s| s.apply(state(&[done], &json!([]))));
    assert_eq!(count(&rt, "Two bags"), 1);
    assert!(!says(&rt, "writing…") && !says(&rt, "the words so far"));
}

#[test]
fn what_is_read_further_up_does_not_move_and_the_end_is_followed() {
    let long = "One more line of the answer.\n\n".repeat(20);
    let mut rt = works(notes(), DESKTOP);
    let end = |rt: &Runtime<State>, key: &str| {
        let [_, y, _, height] = rect(rt, key);
        y + height
    };
    update_in_place(&mut rt, |s| s.apply(words("t-1", 0, &long)));
    assert!(at_end(&rt) && end(&rt, TURN) <= end(&rt, "crew-group-transcript") + 1.0, "the end is followed");

    // Over the words that are being written.
    for _ in 0..16 {
        rt.wheel(800.0, 400.0, 120.0);
        rt.frame(0.016);
    }
    rest(&mut rt);
    assert!(!at_end(&rt), "it is read further up");
    let top = rect(&rt, "crew-group-transcript")[1];
    let seen = (1..=50).map(|n| format!("crew-group-message-m-{n}")).find(|key| rect(&rt, key)[1] > top).expect("a message in view");
    let before = rect(&rt, &seen)[1];
    update_in_place(&mut rt, |s| s.apply(words("t-1", long.len(), &long)));
    assert!((rect(&rt, &seen)[1] - before).abs() <= 1.0, "while it grows");
    let whole = long.repeat(2);
    update_in_place(&mut rt, |s| s.apply(ended(&json!({"state": "done", "text": whole.trim()}))));
    assert!((rect(&rt, &seen)[1] - before).abs() <= 1.0, "when it is stored");
}

/// In Simple who was asked has only a row in the plan until they say something.
#[test]
fn a_teammate_who_was_asked_keeps_the_row_their_words_gave_them() {
    let mut rt = works(vec![], DESKTOP);
    let asked = json!({"cause": "handoff", "fromTurnId": "t-1", "memberId": "mia", "memberName": "Mia", "title": "Tell the regulars", "startedAt": 910});
    update(&mut rt, |s| s.apply(room_delta(&json!([turn("t-2", 910, &asked)]))));
    assert!(!present(&rt, "crew-group-turn-t-2"));
    for text in ["I will ask. ", "", "All know. "] {
        update(&mut rt, |s| s.apply(words("t-2", 0, text)));
        assert!(present(&rt, "crew-group-turn-t-2"), "{text:?}");
    }
    let mut done = turn("t-2", 911, &asked);
    done["state"] = json!("done");
    done["text"] = json!("All know.");
    update(&mut rt, |s| s.apply(room_delta(&json!([done]))));
    assert!(present(&rt, "crew-group-turn-t-2"));
    assert_eq!(count(&rt, "All know."), 1);
}
