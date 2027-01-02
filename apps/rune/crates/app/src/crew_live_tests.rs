//! An answer in a group while it is written: it grows where it stands, the stored one takes its
//! place, and nothing says that more comes when that is not known.

use client::link::Status;
use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use crate::crew::live_words::QUIET_SECS;
use crate::crew_approval_guard_tests::{look, wait};
use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::crew_rooms_tests::{at_end, at_work, open_at_work, rect, rest, room_delta, says, scene, turn, update, update_in_place};
use crate::tests::{present, runtime_with, tap};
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
            assert!(at_work(&rt, "Raka is working…"));
            let start = ANSWER.find("bags").expect("bags");
            update(&mut rt, |s| s.apply(words("t-1", 0, &ANSWER[..start])));
            assert!(says(&rt, "Here is what is missing:") && says(&rt, "writing…"));
            assert!(!at_work(&rt, "Raka is working…"), "one line says it");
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
    assert!(!says(&rt, "Let me look") && at_work(&rt, "Raka is working…"));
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
    let seen = (1..=50).map(|n| format!("crew-group-message-m-{n}")).find(|key| present(&rt, key) && rect(&rt, key)[1] > top).expect("a message in view");
    let before = rect(&rt, &seen)[1];
    update_in_place(&mut rt, |s| s.apply(words("t-1", long.len(), &long)));
    assert!((rect(&rt, &seen)[1] - before).abs() <= 1.0, "while it grows");
    let whole = long.repeat(2);
    update_in_place(&mut rt, |s| s.apply(ended(&json!({"state": "done", "text": whole.trim()}))));
    assert!((rect(&rt, &seen)[1] - before).abs() <= 1.0, "when it is stored");
}

/// In Simple who was asked has a row in the plan and a line at the end until they say something.
#[test]
fn a_teammate_who_was_asked_has_a_row_while_there_are_words() {
    let mut rt = works(vec![], DESKTOP);
    let asked = json!({"cause": "handoff", "fromTurnId": "t-1", "memberId": "mia", "memberName": "Mia", "title": "Tell the regulars", "startedAt": 910});
    update(&mut rt, |s| s.apply(room_delta(&json!([turn("t-2", 910, &asked)]))));
    assert!(!present(&rt, "crew-group-turn-t-2"));
    open_at_work(&mut rt);
    for text in ["I will ask. ", "", "All know. "] {
        update(&mut rt, |s| s.apply(words("t-2", 0, text)));
        let rows = ["crew-group-turn-t-2", "crew-group-works-t-2"].map(|key| present(&rt, key));
        assert_eq!(rows, [!text.is_empty(), text.is_empty()], "{text:?}");
    }
    let mut done = turn("t-2", 911, &asked);
    done["state"] = json!("done");
    done["text"] = json!("All know.");
    update(&mut rt, |s| s.apply(room_delta(&json!([done]))));
    assert!(present(&rt, "crew-group-turn-t-2"));
    assert_eq!(count(&rt, "All know."), 1);
}

const CARD: &str = "crew-group-question-q1";
const PRICE: &str = "crew-group-choice-q1-0";

/// Mia's turn, which waits for an answer since `at`.
fn asks(at: i64) -> Value {
    let question = json!({"questionId": "q1", "agentId": "assistant", "text": "Which price is right?", "options": [{"label": "Rp 100.000"}, {"label": "Rp 125.000"}]});
    turn("t-2", 910, &json!({"memberId": "mia", "memberName": "Mia", "createdAt": at, "startedAt": at, "question": question}))
}

/// Bima's turn below the others.
fn below(fields: &Value) -> Value {
    let mut turn = turn("t-3", 920, &json!({"memberId": "bima", "memberName": "Bima", "createdAt": 920, "startedAt": 920}));
    for (key, value) in fields.as_object().expect("fields") {
        turn[key] = value.clone();
    }
    turn
}

/// An older message that comes late, over all that waits.
fn above() -> Output {
    let text = "One more line of the order.\n".repeat(5);
    room_delta(&json!([{"kind": "message", "id": "m-0", "seq": 1, "rev": 930, "at": 0, "text": text, "mentions": []}]))
}

fn answered(rt: &Runtime<State>) -> usize {
    let is_answer = |c: &&Command| matches!(c, Command::Call { kind: WsRequestType::AnswerQuestion, .. });
    rt.state.session.sync.sent.iter().filter(is_answer).count()
}

/// A few frames as the app has them.
fn frames(rt: &mut Runtime<State>) {
    for _ in 0..6 {
        look(rt);
    }
}

/// A press on Mia's first answer. The app looks again before it draws what a press did, so what the
/// answer lets out comes in the same frame.
fn answer(rt: &mut Runtime<State>) {
    rt.poll = Some(|s, now, tx| s.crew_approvals_tick(now, tx));
    tap(rt, PRICE);
    rest(rt);
}

/// Longer than nobody would say that somebody writes.
fn long_after(rt: &mut Runtime<State>) {
    let until = rt.clock() + QUIET_SECS + 0.5;
    while rt.clock() < until {
        rt.frame(0.1);
    }
    frames(rt);
}

#[test]
fn a_card_holds_still_while_others_write_and_their_words_go_on_after_the_answer() {
    for size in [DESKTOP, PHONE] {
        let mut rt = works(vec![], size);
        update(&mut rt, |s| {
            s.apply(words("t-1", 0, "Two bags "));
            s.apply(room_delta(&json!([asks(910), below(&json!({}))])));
        });
        wait(&mut rt);
        let card = rect(&rt, CARD);
        update(&mut rt, |s| {
            s.apply(words("t-1", 9, &"of beans.\n\n".repeat(6)));
            s.apply(words("t-3", 0, "One box of filters"));
        });
        look(&mut rt);
        assert_eq!(rect(&rt, CARD), card, "{size:?}");
        assert!(says(&rt, "Two bags") && !says(&rt, "of beans"));
        assert!(says(&rt, "· writing…"));
        assert!(at_work(&rt, "Bima is writing…") && !says(&rt, "One box"), "who begins says so");

        // No row comes for words that stopped either.
        long_after(&mut rt);
        assert_eq!(rect(&rt, CARD), card, "{size:?}");
        assert!(says(&rt, "· the words so far") && !at_work(&rt, "Raka is working…"));
        assert!(at_work(&rt, "Bima is working…"));

        tap(&mut rt, PRICE);
        assert_eq!(answered(&rt), 1);
        look(&mut rt);
        rt.settle_all();
        rt.frame(0.1);
        assert!(says(&rt, "of beans") && says(&rt, "One box of filters"), "{size:?}");
    }
}

/// The card went and all that was said before dropped by its height.
#[test]
fn nothing_drops_in_a_group_when_its_question_is_answered() {
    let word = || room_delta(&json!([turn("t-2", 911, &json!({"memberId": "mia", "memberName": "Mia", "createdAt": 910, "startedAt": 910, "finishedAt": 960, "state": "done", "text": "Done."}))]));
    let failed = || room_delta(&json!([turn("t-2", 911, &json!({"memberId": "mia", "memberName": "Mia", "createdAt": 910, "startedAt": 910, "finishedAt": 960, "state": "failed", "reason": "turn_failed"}))]));
    let ends: [fn() -> Output; 2] = [word, failed];
    for size in [DESKTOP, PHONE] {
        for end in ends {
            let mut rt = works(notes(), size);
            update(&mut rt, |s| s.apply(room_delta(&json!([asks(910)]))));
            wait(&mut rt);
            assert!(at_end(&rt) && present(&rt, CARD));
            let card = rect(&rt, CARD)[3];
            let high = |rt: &Runtime<State>| rect(rt, "crew-group-message-m-50")[1];
            let before = high(&rt);
            let room = |rt: &Runtime<State>, last: &str| {
                let ([_, y, _, h], [_, at, _, high]) = (rect(rt, "crew-group-entries"), rect(rt, last));
                y + h - at - high
            };
            // What is higher than the card, as a failure with its button is on a phone, pushes the talk
            // up by the rest once the room is filled.
            let stays = |rt: &mut Runtime<State>, what: &str| {
                for n in 0..20 {
                    look(rt);
                    let (at, left) = (high(rt), room(rt, "crew-group-turn-t-2"));
                    let is_full = at < before && left < 40.0;
                    assert!((at - before).abs() < 1.0 || is_full, "{what}, frame {n} at {size:?}: {before} {at}, room {left} of {card}");
                }
            };
            tap(&mut rt, PRICE);
            assert!(!present(&rt, CARD));
            stays(&mut rt, "the answer");
            assert!((high(&rt) - before).abs() < 1.0, "{size:?}: the answer alone fills nothing");
            rt.update(|s, _| s.apply(end()));
            stays(&mut rt, "the end of the turn");
            rt.update(|s, _| s.apply(ended(&json!({"state": "stopped"}))));
            stays(&mut rt, "the end of the other turn, which had no word");
            assert!(room(&rt, "crew-group-turn-t-2") < card + 24.0, "{} for a card of {card}", room(&rt, "crew-group-turn-t-2"));
            let next = json!({"kind": "message", "id": "m-99", "seq": 999, "rev": 999, "at": 999, "text": "Thanks.", "mentions": []});
            update(&mut rt, |s| s.apply(room_delta(&json!([next]))));
            assert!(room(&rt, "crew-group-message-m-99") < 40.0, "{size:?}: {}", room(&rt, "crew-group-message-m-99"));
        }
    }
}

/// Stop before the first word took the room for that word away, and on a phone the one for Copy.
#[test]
fn nothing_drops_in_a_group_when_a_turn_ends_without_a_word() {
    for size in [DESKTOP, PHONE] {
        let mut rt = works(notes(), size);
        let high = |rt: &Runtime<State>| rect(rt, "crew-group-message-m-50")[1];
        let before = high(&rt);
        rt.update(|s, _| s.apply(ended(&json!({"state": "stopped"}))));
        for n in 0..20 {
            look(&mut rt);
            assert!((high(&rt) - before).abs() < 1.0 || high(&rt) < before, "frame {n} at {size:?}: {before} {}", high(&rt));
        }
        assert!(says(&rt, "Raka was stopped before the end."));
    }
}

#[test]
fn a_request_holds_the_words_until_it_is_answered() {
    let mut rt = runtime_with(scene(crew::group_writing_held_scene), DESKTOP);
    wait(&mut rt);
    open_at_work(&mut rt);
    assert!(at_work(&rt, "Mia is writing…") && !says(&rt, "The first two chats"));
    assert!(at_work(&rt, "Bima is working…") && says(&rt, "· writing…"));
    let mut list = ledger(&rt.state);
    list[0]["state"] = json!("answered");
    list[0]["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
    update(&mut rt, |s| s.apply(requests_frame(list)));
    look(&mut rt);
    rt.settle_all();
    rt.frame(0.1);
    assert!(says(&rt, "The first two chats") && !at_work(&rt, "Mia is writing…"));
}

#[test]
fn a_card_far_from_what_is_read_holds_no_words() {
    let mut rt = works(vec![asks(0)], DESKTOP);
    update(&mut rt, |s| s.apply(room_delta(&json!(notes()))));
    rest(&mut rt);
    frames(&mut rt);
    update_in_place(&mut rt, |s| s.apply(words("t-1", 0, "Two bags ")));
    look(&mut rt);
    update_in_place(&mut rt, |s| s.apply(words("t-1", 9, "of beans")));
    assert!(present(&rt, CARD) && says(&rt, "Two bags of beans"));
}

#[test]
fn a_card_that_moved_takes_no_press_until_it_stood_for_a_moment() {
    for size in [DESKTOP, PHONE] {
        let mut rt = works(vec![], size);
        update(&mut rt, |s| s.apply(room_delta(&json!([asks(910)]))));
        wait(&mut rt);
        let before = rect(&rt, CARD);
        rt.update_if(|s, _| {
            s.apply(above());
            true
        });
        frames(&mut rt);
        assert!((rect(&rt, CARD)[1] - before[1]).abs() > 4.0, "what came above moved it");
        tap(&mut rt, PRICE);
        assert_eq!(answered(&rt), 0, "too early at {size:?}");
        rest(&mut rt);
        wait(&mut rt);
        tap(&mut rt, PRICE);
        assert_eq!(answered(&rt), 1, "{size:?}");
    }
}

#[test]
fn a_card_that_was_scrolled_takes_a_press_at_once() {
    let mut rt = works(notes(), DESKTOP);
    let long = "One line of the answer.\n\n".repeat(8);
    let done = below(&json!({"state": "done", "text": long, "finishedAt": 950}));
    update(&mut rt, |s| s.apply(room_delta(&json!([asks(910), done]))));
    rest(&mut rt);
    wait(&mut rt);
    let before = rect(&rt, CARD);
    rt.wheel(800.0, 400.0, 60.0);
    frames(&mut rt);
    assert!((rect(&rt, CARD)[1] - before[1]).abs() > 4.0, "it went with the wheel");
    tap(&mut rt, PRICE);
    assert_eq!(answered(&rt), 1);
}

#[test]
fn a_question_nobody_looked_at_yet_takes_no_press() {
    let mut rt = works(vec![], DESKTOP);
    look(&mut rt);
    update(&mut rt, |s| s.apply(room_delta(&json!([asks(910)]))));
    tap(&mut rt, PRICE);
    assert_eq!(answered(&rt), 0);
    wait(&mut rt);
    tap(&mut rt, PRICE);
    assert_eq!(answered(&rt), 1);
}

#[test]
fn words_that_stop_coming_say_what_the_teammate_does() {
    let mut rt = works(vec![], DESKTOP);
    update(&mut rt, |s| s.apply(words("t-1", 0, "Two bags ")));
    frames(&mut rt);
    assert!(says(&rt, "· writing…"));
    let first = rect(&rt, WORDS);
    long_after(&mut rt);
    assert!(at_work(&rt, "Raka is working…") && !says(&rt, "writing…") && says(&rt, "· the words so far"));
    assert!(says(&rt, "Two bags") && is_near(rect(&rt, WORDS), first), "the words stay where they are");

    update(&mut rt, |s| s.apply(words("t-1", 9, "of beans ")));
    look(&mut rt);
    assert!(says(&rt, "· writing…") && !at_work(&rt, "Raka is working…"));
}

#[test]
fn on_a_phone_the_name_line_says_writing_before_whom_it_is_for() {
    let mut rt = works(vec![], PHONE);
    let asked = json!({
        "cause": "handoff", "fromMemberId": "nina", "fromMemberName": "Nina of the shop in Bandung",
        "createdAt": 900, "startedAt": 900,
    });
    update(&mut rt, |s| {
        s.crew.detailed = true;
        s.apply(room_delta(&json!([turn("t-1", 901, &asked)])));
        s.apply(words("t-1", 0, "Two bags "));
    });
    let [x, _, width, _] = rect(&rt, "so-far");
    let [row, _, wide, _] = rect(&rt, TURN);
    assert!(says(&rt, "· writing…") && width > 40.0 && x + width <= row + wide + 0.5, "{x} {width} in {row} {wide}");
    let drawn = rt.elements();
    let whom = drawn.iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains("for Nina"))).expect("for whom");
    assert!(whom.rect[0] >= x + width, "it comes after");
}

/// The app's looks for `secs` from now on.
fn looks_for(rt: &mut Runtime<State>, secs: f64) {
    let until = rt.clock() + secs;
    while rt.clock() < until {
        look(rt);
    }
}

fn opacity(rt: &Runtime<State>, key: &str) -> f32 {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).opacity
}

/// The answer of somebody else stands under the card, also when the talk was read at its end.
#[test]
fn a_card_stays_under_the_pointer_while_others_send_their_answers() {
    for size in [DESKTOP, PHONE] {
        for (before, lines) in [(notes(), 40), (notes(), 1), (vec![], 5)] {
            let mut rt = works(before, size);
            rt.poll = Some(|s, now, tx| s.crew_approvals_tick(now, tx));
            update(&mut rt, |s| {
                s.apply(room_delta(&json!([asks(910)])));
            });
            wait(&mut rt);
            rest(&mut rt);
            assert!(at_end(&rt), "the talk is read at its end");
            let stood = rect(&rt, CARD);
            rt.update_if(|s, _| {
                s.apply(ended(&json!({"state": "done", "text": "One line of the answer.\n\n".repeat(lines)})));
                true
            });
            for _ in 0..10 {
                looks_for(&mut rt, 0.03);
                let now = rect(&rt, CARD);
                assert!((now[1] - stood[1]).abs() < 1.0, "{size:?}, {lines} lines: {stood:?} {now:?}");
            }
            assert!(rect(&rt, TURN)[1] > stood[1] + stood[3], "{size:?}: the answer is under it");
            tap(&mut rt, PRICE);
            assert_eq!(answered(&rt), 1, "{size:?}, {lines} lines: and takes the press");
        }
    }
}

#[test]
fn a_card_is_dim_while_it_settles_and_never_flickers_while_it_stays() {
    for size in [DESKTOP, PHONE] {
        let mut rt = works(vec![], size);
        wait(&mut rt);
        update(&mut rt, |s| s.apply(room_delta(&json!([asks(910)]))));
        look(&mut rt);
        assert!(opacity(&rt, PRICE) < 0.95, "it only just came");
        wait(&mut rt);
        rest(&mut rt);
        assert!(opacity(&rt, PRICE) > 0.99);

        // Something comes below it, and it stays.
        rt.update_if(|s, _| {
            s.apply(room_delta(&json!([below(&json!({"state": "done", "text": "One box.", "finishedAt": 950}))])));
            true
        });
        let stood = rect(&rt, CARD);
        for _ in 0..12 {
            look(&mut rt);
            assert!(opacity(&rt, PRICE) > 0.99, "no flicker at {size:?}");
        }
        assert_eq!(rect(&rt, CARD), stood);

        // Something comes above it.
        rt.update_if(|s, _| {
            s.apply(above());
            true
        });
        looks_for(&mut rt, 0.2);
        assert!(opacity(&rt, PRICE) < 0.95, "it moved");
        wait(&mut rt);
        rest(&mut rt);
        assert!(opacity(&rt, PRICE) > 0.99);
    }
}

#[test]
fn words_that_wait_for_a_card_out_of_view_say_where_it_is() {
    let mut rt = works(notes(), DESKTOP);
    let done = below(&json!({"state": "done", "text": "One line of the answer.\n\n".repeat(8), "finishedAt": 950}));
    update(&mut rt, |s| {
        s.apply(words("t-1", 0, "Two bags "));
        s.apply(room_delta(&json!([asks(910), done])));
    });
    wait(&mut rt);
    update_in_place(&mut rt, |s| s.apply(words("t-1", 9, "of beans ")));
    look(&mut rt);
    assert!(says(&rt, "· writing…") && !says(&rt, "after your answer"), "the card is in view and says it");

    // Up until the card is below the talk, and the words are still there.
    let talk = rect(&rt, "crew-group-transcript");
    for _ in 0..40 {
        if rect(&rt, CARD)[1] >= talk[1] + talk[3] {
            break;
        }
        rt.wheel(800.0, 400.0, 40.0);
        rt.frame(0.016);
        look(&mut rt);
    }
    rest(&mut rt);
    look(&mut rt);
    look(&mut rt);
    assert!(says(&rt, "· goes on after your answer below") && !says(&rt, "· writing…"));
    assert!(says(&rt, "Two bags") && !says(&rt, "of beans"), "they still wait");
}

/// Nobody knows how old the words are that a group opens with.
#[test]
fn a_group_that_is_opened_does_not_say_that_somebody_writes_until_a_word_comes() {
    let mut s = scene(crew::group_empty_scene);
    s.session.status = Status::Live;
    let runs = turn("t-1", 900, &json!({"createdAt": 900, "startedAt": 900}));
    s.apply(state(&[runs], &json!([{"turnId": "t-1", "text": "Two bags "}])));
    let mut rt = runtime_with(s, DESKTOP);
    frames(&mut rt);
    assert!(says(&rt, "Two bags") && at_work(&rt, "Raka is working…") && !says(&rt, "writing…"));
    update(&mut rt, |s| s.apply(words("t-1", 9, "of beans ")));
    look(&mut rt);
    assert!(says(&rt, "· writing…") && !at_work(&rt, "Raka is working…"));
}

/// A long answer that was held comes out below what is in view.
#[test]
fn after_the_answer_the_talk_stays_and_what_came_out_below_is_not_read() {
    const MINE: &str = "crew-group-turn-t-2";
    let mut rt = works(notes(), DESKTOP);
    update(&mut rt, |s| s.apply(room_delta(&json!([asks(910), below(&json!({}))]))));
    wait(&mut rt);
    let long = (1..=60).map(|n| format!("- Crate {n}")).collect::<Vec<_>>().join("\n");
    update_in_place(&mut rt, |s| s.apply(words("t-3", 0, &long)));
    look(&mut rt);
    assert!(at_end(&rt) && !says(&rt, "Crate 60"));

    answer(&mut rt);
    assert!(says(&rt, "Crate 1") && !at_end(&rt), "the end is below");
    let (view, mine) = (rect(&rt, "crew-group-transcript"), rect(&rt, MINE));
    assert!(mine[1] >= view[1] && mine[1] + mine[3] <= view[1] + view[3], "the talk stays where the card was: {mine:?} in {view:?}");
    let talk = model::crew_rooms::scope("shop-team");
    assert!(rt.state.session.chat.reader.is_away(&talk), "so nothing counts as read");
    assert!(present(&rt, &format!("chat-latest-{talk}")), "and one press leads to the end");
}

/// All that came out is in view, so the talk goes on to follow its end.
#[test]
fn after_the_answer_a_talk_that_shows_all_of_it_follows_its_end() {
    let mut rt = works(notes(), DESKTOP);
    update(&mut rt, |s| s.apply(room_delta(&json!([asks(910), below(&json!({}))]))));
    wait(&mut rt);
    update_in_place(&mut rt, |s| s.apply(words("t-3", 0, "One box ")));
    look(&mut rt);
    answer(&mut rt);
    assert!(says(&rt, "One box") && at_end(&rt));
    let long = "One line of the answer.\n\n".repeat(20);
    update_in_place(&mut rt, |s| s.apply(words("t-3", 0, &long)));
    assert!(at_end(&rt));
}
