//! The Crew transcript while a reply streams: nothing below the words covers them, on any frame
//! of the motion a new line sets off.
use client::ws::Output;
use rune::{Cx, El, Env, Runtime, col, text};
use serde_json::json;
use troupe_protocol::ws::WsError;

use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::sync::Pending;
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const SIZES: [(f32, f32); 3] = [(1440.0, 900.0), (820.0, 900.0), (390.0, 844.0)];
const FRAME: f64 = 1.0 / 60.0;

fn words(count: usize) -> String {
    const SOME: [&str; 8] = [
        "the", "parcel", "left", "Bandung", "this", "morning", "and", "arrives",
    ];
    (0..count)
        .map(|n| SOME[n % SOME.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

/// How far down the text under `part` of the tree is drawn, and its laid-out height. A text's
/// box can lag its words while it moves, so this reads the words' own height, cut where a clip
/// cuts them.
fn drawn<S: 'static>(rt: &Runtime<S>, part: &str) -> (f32, f32) {
    let (mut end, mut height) = (f32::MIN, 0.0);
    for e in rt
        .elements()
        .iter()
        .filter(|e| !e.exiting && e.path.contains(part))
    {
        let Some([_, h]) = e.text_size else { continue };
        let mut bottom = e.rect[1] + e.inset[1] + h;
        if e.visible[3] + 0.5 < e.rect[3] {
            bottom = bottom.min(e.visible[1] + e.visible[3]);
        }
        end = end.max(bottom);
        height += h;
    }
    assert!(height > 0.0, "no text under {part}");
    (end, height)
}

fn top<S: 'static>(rt: &Runtime<S>, key: &str) -> f32 {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is on screen"))
        .rect[1]
}

fn reply(s: &mut State, count: usize, streaming: bool) {
    let messages = s
        .session
        .chat
        .acp
        .messages
        .get_mut("crew-mia")
        .expect("the chat");
    *messages.last_mut().expect("the reply") = serde_json::from_value(json!({
        "id": "a2", "role": "agent", "blocks": [{"type": "text", "text": words(count)}],
        "streaming": streaming, "timestamp": 4.0
    }))
    .expect("a message");
}

/// Streams the last reply longer, then settles it, checking every frame that `next` starts at or
/// below the end of the drawn words.
fn stream_above(scene: fn(&mut State), next: &str) {
    for size in SIZES {
        for start in [3, 40, 110] {
            let mut s = State::default();
            scene(&mut s);
            reply(&mut s, start, true);
            let mut rt = runtime_with(s, size);
            rt.settle_all();
            rt.frame(FRAME);
            let before = drawn(&rt, "md-a2").1;
            let check = |rt: &Runtime<State>, when: &str| {
                let (end, top) = (drawn(rt, "md-a2").0, top(rt, next));
                assert!(
                    top >= end - 0.5,
                    "{next} at {top} covers words that end at {end}: {size:?}, {start} words, {when}"
                );
            };
            check(&rt, "at rest");
            for chunk in 1..=4 {
                rt.update(|s, _| reply(s, start + chunk * 12, true));
                rt.frame(0.0);
                check(&rt, "as the chunk lands");
                for n in 0..8 {
                    rt.frame(FRAME);
                    check(&rt, &format!("chunk {chunk}, frame {n}"));
                }
            }
            assert!(drawn(&rt, "md-a2").1 > before, "the chunks added a line");
            rt.update(|s, _| reply(s, start + 60, false));
            for n in 0..60 {
                rt.frame(FRAME);
                check(&rt, &format!("settling, frame {n}"));
            }
            rt.settle_all();
            rt.frame(FRAME);
            check(&rt, "settled");
        }
    }
}

#[test]
fn a_streaming_reply_is_never_covered_by_the_working_row() {
    stream_above(crew::working_scene, "crew-working-crew-mia");
}

fn says_next(s: &mut State, message: serde_json::Value) {
    let messages = s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat");
    messages.push(serde_json::from_value(message).expect("a message"));
}

/// The row that says "Mia is thinking…" has her face, and so have the first words. She is there
/// once, on each frame, also when a second try answers the same message.
#[test]
fn the_first_words_take_the_place_of_the_row_that_said_she_thinks() {
    for size in SIZES {
        let mut s = State::default();
        crew::working_scene(&mut s);
        says_next(&mut s, json!({"id": "u9", "role": "user", "blocks": [{"type": "text", "text": "And the parcel?"}], "streaming": false, "timestamp": 50.0}));
        let mut rt = runtime_with(s, size);
        for id in ["a9", "a10"] {
            let said = format!("crew-said-{id}");
            rt.update(|s, _| s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat").retain(|m| m.id != "a9"));
            rt.settle_all();
            rt.frame(FRAME);
            assert!(top(&rt, "crew-working-crew-mia") > 0.0 && !present(&rt, &said));
            rt.update_if(|s, _| {
                says_next(s, json!({"id": id, "role": "agent", "blocks": [{"type": "text", "text": words(30)}], "streaming": true, "timestamp": 51.0}));
                true
            });
            for n in 0..20 {
                rt.frame(FRAME);
                let when = format!("{size:?}, {id}, frame {n}");
                let elements = rt.elements();
                let rows: Vec<_> = elements.iter().filter(|e| e.key.as_deref() == Some("crew-working-crew-mia")).collect();
                assert!(rows.len() == 1 && !rows[0].exiting, "one row says what she does: {when}");
                let said = elements.iter().find(|e| e.key.as_deref() == Some(said.as_str())).expect("the answer");
                assert_eq!(said.opacity, 1.0, "it stands there at once: {when}");
                assert!(rows[0].rect[1] >= drawn(&rt, &format!("md-{id}")).0 - 0.5, "the row covers the words: {when}");
            }
        }
    }
}

/// The first word came with a name and a row under it, and all that was said before went up by as much.
#[test]
fn nothing_moves_when_the_first_word_comes() {
    for size in SIZES {
        for steps in [false, true] {
            let mut s = State::default();
            crew::working_scene(&mut s);
            says_next(&mut s, json!({"id": "u9", "role": "user", "blocks": [{"type": "text", "text": "And the parcel?"}], "streaming": false, "timestamp": 50.0}));
            if steps {
                step(&mut s, "look", 51.0);
            }
            let mut rt = runtime_with(s, size);
            rt.settle_all();
            rt.frame(FRAME);
            let high = |rt: &Runtime<State>| {
                let rows = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-chat-rows-crew-mia"));
                rows.expect("the rows of the talk").rect[3]
            };
            let before = high(&rt);
            // The first piece of an answer can be blank.
            for said in ["\n", "It left"] {
                rt.update(|s, _| {
                    s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat").retain(|m| m.id != "a9");
                    says_next(s, json!({"id": "a9", "role": "agent", "blocks": [{"type": "text", "text": said}], "streaming": true, "timestamp": 52.0}));
                });
                for n in 0..20 {
                    rt.frame(FRAME);
                    assert!((high(&rt) - before).abs() < 1.0, "{size:?}, steps {steps}, {said:?}, frame {n}: {before} {}", high(&rt));
                }
            }
            assert!(present(&rt, "crew-message-a9") && present(&rt, "crew-working-crew-mia"));
        }
    }
}

/// A talk that is longer than its page, with Mia's request at its end.
fn long_asking(size: (f32, f32)) -> Runtime<State> {
    let mut rt = asking(size);
    rt.update(|s, _| {
        let messages = s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat");
        for n in 0..24_u8 {
            let role = if n % 2 == 0 { "user" } else { "agent" };
            let said = json!({"id": format!("old-{n}"), "role": role, "blocks": [{"type": "text", "text": words(30)}], "streaming": false, "timestamp": 0.01 * f64::from(n)});
            messages.insert(usize::from(n), serde_json::from_value(said).expect("a message"));
        }
    });
    rt.settle_all();
    rt.frame(FRAME);
    assert_eq!(rt.scroll_at_bottom(&ui::chat::scroll_key("crew-mia")), Some(true));
    rt
}

/// How far the talk goes on under its last row.
fn under(rt: &Runtime<State>, last: &str) -> f32 {
    let end = |key: &str| {
        let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
        let [_, y, _, h] = found.unwrap_or_else(|| panic!("{key} is on screen")).rect;
        y + h
    };
    end("crew-chat-rows-crew-mia") - end(last)
}

fn yes(s: &mut State) {
    let mut list = ledger(s);
    list[0]["state"] = json!("answered");
    list[0]["answer"] = json!({"optionId": "allow", "at": 6, "edited": false});
    s.apply(requests_frame(list));
}

fn says_of_mia(s: &mut State, said: &str, streaming: bool) {
    s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat").retain(|m| m.id != "a9");
    says_next(s, json!({"id": "a9", "role": "agent", "blocks": [{"type": "text", "text": said}], "streaming": streaming, "timestamp": 60.0}));
}

fn turn_ends(s: &mut State) {
    let idle = json!({"id": "crew-mia", "agentId": "assistant", "status": "active", "title": null, "activeTurn": false});
    s.session.chat.acp.sessions.insert("crew-mia".into(), serde_json::from_value(idle).expect("a session"));
}

/// Makes a change and looks for 20 frames whether what was said before stays where it is.
fn stays(rt: &mut Runtime<State>, key: &str, what: &str, change: impl FnOnce(&mut State)) {
    let before = top(rt, key);
    rt.update(|s, _| change(s));
    for n in 0..20 {
        rt.frame(FRAME);
        let now = top(rt, key);
        assert!((now - before).abs() < 1.0, "{what}, frame {n}: from {before} to {now}");
    }
}

/// The letter of [`asking`] is higher than what a phone shows of the talk.
const CARDS: [(f32, f32); 4] = [SIZES[0], SIZES[1], SIZES[2], (320.0, 640.0)];

fn place(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("{key} is on screen")).rect
}

/// What came of request `id` is in the view of `talk` with some of the talk above it, and what is
/// empty under `last` is no more than the view less the 360 px that a phone keeps for the talk.
fn result_shows(rt: &Runtime<State>, talk: &str, id: &str, last: &str, what: &str) {
    let [_, view, _, high] = place(rt, &ui::chat::scroll_key(talk));
    let [_, result, _, tall] = place(rt, &format!("crew-approval-result-{id}"));
    let [_, y, _, h] = place(rt, last);
    assert!(result - view >= 100.0 && result + tall <= view + high, "{what}: {result} in {view} and {high}");
    let empty = view + high - y - h;
    assert!((0.0..=high - 360.0 + 40.0).contains(&empty), "{what}: {empty} of {high} is empty");
}

/// The host has the yes. Nothing drops, unless the card was too tall to leave its room.
fn answered(rt: &mut Runtime<State>, size: (f32, f32)) {
    tap(rt, "crew-approval-send-perm-mia");
    if size.0 > 700.0 {
        return stays(rt, "crew-message-a2", &format!("the list says yes, {size:?}"), yes);
    }
    rt.update(|s, _| yes(s));
    for n in 0..20 {
        rt.frame(FRAME);
        result_shows(rt, "crew-mia", "perm-mia", "crew-now-room", &format!("{size:?}, frame {n}"));
    }
    let [_, _, _, view] = place(rt, &ui::chat::scroll_key("crew-mia"));
    let room = under(rt, "crew-now-room");
    assert!(room > (view - 360.0) * 0.6, "{size:?}: {room} in {view}, the words that come have room");
}

/// The card went and all that was said before dropped by its height.
#[test]
fn nothing_drops_when_a_request_is_answered() {
    for size in CARDS {
        for answer in ["Sent.", ""] {
            let what = |what: &str| format!("{what}, {size:?}, {answer:?}");
            let mut rt = long_asking(size);
            let card = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-approval-perm-mia")).expect("the card").rect[3];
            answered(&mut rt, size);
            assert!(!present(&rt, "crew-approval-perm-mia") && present(&rt, "crew-working-crew-mia"));
            assert!(under(&rt, "crew-now-room") < card, "{} for a card of {card}", under(&rt, "crew-now-room"));
            if !answer.is_empty() {
                stays(&mut rt, "crew-message-a2", &what("one word"), |s| says_of_mia(s, answer, true));
                stays(&mut rt, "crew-message-a2", &what("it is all"), |s| says_of_mia(s, answer, false));
            }
            // With a word, or without one when it failed.
            stays(&mut rt, "crew-message-a2", &what("the turn ends"), turn_ends);

            rt.update(|s, _| says_next(s, json!({"id": "u10", "role": "user", "blocks": [{"type": "text", "text": "Thanks."}], "streaming": false, "timestamp": 70.0})));
            rt.settle_all();
            rt.frame(FRAME);
            assert!(under(&rt, "crew-message-u10") < 40.0, "{}: {}", what("the next message"), under(&rt, "crew-message-u10"));
        }
    }
}

/// An answer that is longer than the card pushes the talk up only once it has filled the room.
#[test]
fn an_answer_fills_the_room_of_the_card_before_anything_moves() {
    // What a talk keeps free under its end, and four lines, which is all that 15 words can take.
    const FILLED: f32 = 24.0 + 4.0 * 26.0;
    for size in CARDS {
        let mut rt = long_asking(size);
        answered(&mut rt, size);
        // Far above what shows no row is laid out.
        let a2 = |rt: &Runtime<State>| if present(rt, "crew-message-a2") { top(rt, "crew-message-a2") } else { f32::MIN };
        let before = top(&rt, "crew-message-a2");
        let mut room = under(&rt, "crew-now-room");
        for count in (5..400).step_by(15) {
            rt.update(|s, _| says_of_mia(s, &words(count), true));
            for n in 0..6 {
                rt.frame(FRAME);
                let at = a2(&rt);
                assert!(at <= before + 1.0, "it never drops: {size:?}, {count} words, frame {n}: {before} {at}");
                assert!(room < FILLED || (at - before).abs() < 1.0, "there was room, {room}: {size:?}, {count} words, frame {n}: {before} {at}");
            }
            room = under(&rt, "crew-now-room");
        }
        assert!(room < 40.0 && a2(&rt) < before - 100.0, "{size:?}: {room}");
    }
}

/// The same in a group, where it is Raka's post.
#[test]
fn what_came_of_a_tall_card_is_in_view_in_a_group() {
    for size in [(390.0, 844.0), (320.0, 640.0)] {
        let mut s = State::default();
        crew::group_approval_scene(&mut s);
        let mut rt = runtime_with(s, size);
        rt.settle_all();
        rt.frame(FRAME);
        let talk = "group:shop-team";
        let [_, _, _, view] = place(&rt, &ui::chat::scroll_key(talk));
        assert!(size.0 > 360.0 || place(&rt, "crew-approval-perm-raka")[3] > view, "the card is higher than the view");
        let mut list = ledger(&rt.state);
        list[0]["turnId"] = json!("crew-t-raka");
        list[0]["state"] = json!("answered");
        list[0]["answer"] = json!({"optionId": "allow", "at": 6, "edited": false});
        rt.update(|s, _| s.apply(requests_frame(list)));
        for n in 0..20 {
            rt.frame(FRAME);
            result_shows(&rt, talk, "perm-raka", "crew-group-turn-t-raka", &format!("{size:?}, frame {n}"));
        }
        assert!(!present(&rt, "crew-approval-perm-raka"));
    }
}

/// Stop before the first word took the row and the room kept for the word away at once.
#[test]
fn nothing_drops_when_a_turn_ends_without_a_word() {
    for size in SIZES {
        let mut rt = long_asking(size);
        rt.update(|s, _| {
            s.session.chat.acp.pending_permissions.remove("perm-mia");
            s.crew_ui.approvals.requests.clear();
            says_next(s, json!({"id": "u9", "role": "user", "blocks": [{"type": "text", "text": "And the parcel?"}], "streaming": false, "timestamp": 50.0}));
        });
        rt.settle_all();
        rt.frame(FRAME);
        assert!(present(&rt, "crew-working-crew-mia"));
        stays(&mut rt, "crew-message-u9", &format!("the turn ends, {size:?}"), turn_ends);
        assert!(!present(&rt, "crew-working-crew-mia"));
    }
}

/// The room goes where nobody sees it go, and it does not come back at the end of the talk.
#[test]
fn the_room_of_a_card_is_gone_once_it_was_scrolled_away() {
    for size in SIZES {
        let mut rt = long_asking(size);
        answered(&mut rt, size);
        assert!(under(&rt, "crew-now-room") > 60.0, "{size:?}");
        let mut before = top(&rt, "crew-message-a2");
        for _ in 0..60 {
            rt.wheel(size.0 / 2.0, 400.0, 20.0);
            rt.frame(FRAME);
            // Far below what shows no row is laid out.
            if before > size.1 && !present(&rt, "crew-message-a2") {
                break;
            }
            let now = top(&rt, "crew-message-a2");
            assert!(now >= before - 0.5 && now - before < 60.0, "it goes with the wheel: {before} {now}");
            before = now;
        }
        // It is not there any more on the way back either.
        rt.update_if(|_, tx| {
            tx.scroll_to_bottom_instant(ui::chat::scroll_key("crew-mia"));
            true
        });
        for _ in 0..30 {
            rt.frame(0.1);
        }
        assert!(under(&rt, "crew-now-room") < 40.0, "{size:?}: {}", under(&rt, "crew-now-room"));
    }
}

#[test]
fn another_size_of_the_window_takes_the_room_of_a_card() {
    let mut rt = long_asking(SIZES[0]);
    answered(&mut rt, SIZES[0]);
    rt.set_viewport((1440.0, 700.0), 1.0);
    for _ in 0..30 {
        rt.frame(0.1);
    }
    assert!(under(&rt, "crew-now-room") < 40.0, "{}", under(&rt, "crew-now-room"));
}

fn answered_scene(s: &mut State) {
    crew::approval_chat_scene(s);
    s.session.chat.acp.pending_permissions.remove("perm-mia");
    let mut list = ledger(s);
    list[0]["state"] = json!("answered");
    // After the reply on screen (timestamp 4), so the result sits right under its text.
    list[0]["answer"] = json!({"optionId": "allow", "at": 5, "edited": false});
    s.apply(requests_frame(list));
}

#[test]
fn a_streaming_reply_is_never_covered_by_an_approvals_result() {
    stream_above(answered_scene, "crew-approval-result-perm-mia");
}

/// The request is on screen once, whole, and under the words of `above`.
fn one_card(rt: &Runtime<State>, id: &str, above: &str, when: &str) {
    let names = [format!("crew-approval-{id}"), format!("crew-approval-result-{id}")];
    let elements = rt.elements();
    let cards: Vec<_> = elements.iter().filter(|e| e.key.as_ref().is_some_and(|key| names.contains(key))).collect();
    assert_eq!(cards.len(), 1, "one card or its line, with those that leave: {when}");
    let card = cards[0];
    assert_eq!(card.opacity, 1.0, "it does not fade: {when}");
    let end = drawn(rt, above).0;
    assert!(card.rect[1] >= end - 0.5, "at {} it covers words that end at {end}: {when}", card.rect[1]);
    let working = elements.iter().find(|e| e.key.as_deref() == Some("crew-working-crew-mia") && !e.exiting);
    if let Some(working) = working {
        let bottom = card.rect[1] + card.rect[3];
        assert!(working.rect[1] >= bottom - 0.5, "the row under it covers it: {when}");
    }
}

/// Makes a change and looks at the first frames it sets off and at the last one.
fn watched(rt: &mut Runtime<State>, id: &str, above: &str, what: &str, change: impl FnOnce(&mut State)) {
    rt.update(|s, _| change(s));
    rt.frame(0.0);
    one_card(rt, id, above, &format!("as {what}"));
    for n in 0..20 {
        rt.frame(FRAME);
        one_card(rt, id, above, &format!("{what}, frame {n}"));
    }
    rt.settle_all();
    rt.frame(FRAME);
    one_card(rt, id, above, &format!("after {what}"));
}

fn step(s: &mut State, id: &str, at: f64) {
    let step = json!({"toolCallId": id, "title": "Send the reply", "status": "completed", "timestamp": at});
    let tools = s.session.chat.acp.tool_calls.get_mut("crew-mia").expect("the tools");
    tools.push(serde_json::from_value(step).expect("a tool"));
}

/// The card was drawn under the message, then under the steps, then as a row: each time the one
/// before was still leaving, and the reader saw two.
#[test]
fn a_request_is_drawn_once_from_the_question_to_the_next_words() {
    for size in SIZES {
        let mut s = State::default();
        crew::approval_chat_scene(&mut s);
        let working = {
            let mut s = State::default();
            crew::working_scene(&mut s);
            s.session.chat.acp.sessions.remove("crew-mia").expect("a session at work")
        };
        s.session.chat.acp.sessions.insert("crew-mia".into(), working);
        reply(&mut s, 40, false);
        let asked = s.session.chat.acp.pending_permissions.remove("perm-mia").expect("the request");
        let pending = ledger(&s);
        s.crew_ui.approvals.requests.clear();
        let mut answered = pending.clone();
        answered[0]["state"] = json!("answered");
        answered[0]["answer"] = json!({"optionId": "allow", "at": 6, "edited": false});

        let mut rt = runtime_with(s, size);
        rt.settle_all();
        rt.frame(FRAME);
        assert!(!present(&rt, "crew-approval-perm-mia"));
        watched(&mut rt, "perm-mia", "md-a2", "the request arrives", |s| {
            s.session.chat.acp.pending_permissions.insert("perm-mia".into(), asked);
            s.apply(requests_frame(pending));
        });
        assert!(present(&rt, "crew-approval-place-perm-mia"), "it is a row of its own");
        watched(&mut rt, "perm-mia", "crew-steps-crew-mia-send", "a step comes before it", |s| step(s, "send", 5.0));
        watched(&mut rt, "perm-mia", "crew-steps-crew-mia-send", "it is answered", |s| {
            s.session.chat.acp.pending_permissions.remove("perm-mia");
            s.apply(requests_frame(answered));
        });
        assert!(present(&rt, "crew-approval-result-perm-mia"));
        watched(&mut rt, "perm-mia", "crew-steps-crew-mia-send", "the member goes on", |s| {
            let said = json!({"id": "a3", "role": "agent", "blocks": [{"type": "text", "text": words(30)}], "streaming": true, "timestamp": 7.0});
            let messages = s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat");
            messages.push(serde_json::from_value(said).expect("a message"));
        });
        assert!(top(&rt, "crew-message-a3") > top(&rt, "crew-approval-result-perm-mia"));
    }
}

/// Mia's request while her turn runs, with her words over it.
fn asking(size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    crew::approval_chat_scene(&mut s);
    let mut at_work = State::default();
    crew::working_scene(&mut at_work);
    let session = at_work.session.chat.acp.sessions.remove("crew-mia").expect("a session at work");
    s.session.chat.acp.sessions.insert("crew-mia".into(), session);
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(FRAME);
    rt
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// The chat drops its prompt with the press, and the list that says "answered" comes later.
#[test]
fn a_request_stays_where_it_is_until_the_host_says_that_it_was_answered() {
    for size in SIZES {
        for press in ["send", "reject"] {
            let mut rt = asking(size);
            let mut answered = ledger(&rt.state);
            let place = top(&rt, "crew-approval-place-perm-mia");
            tap(&mut rt, &format!("crew-approval-{press}-perm-mia"));
            assert!(rt.state.session.chat.acp.pending_permissions.is_empty(), "the answer left through the chat");
            for n in 0..30 {
                let when = format!("{press}, frame {n} at {size:?}");
                one_card(&rt, "perm-mia", "md-a2", &when);
                assert!((top(&rt, "crew-approval-place-perm-mia") - place).abs() < 0.5, "it moved: {when}");
                assert!(says(&rt, "budi@tokorasa.example"), "who gets it is still there: {when}");
                assert!(!present(&rt, "crew-working-crew-mia"), "nothing comes under it: {when}");
                rt.frame(FRAME);
            }
            tap(&mut rt, &format!("crew-approval-{press}-perm-mia"));
            assert_eq!(rt.state.session.sync.pending.values().filter(|p| matches!(p, Pending::Answer(_))).count(), 1, "one answer");

            answered[0]["state"] = json!("answered");
            let option = if press == "send" { "allow" } else { "reject" };
            answered[0]["answer"] = json!({"optionId": option, "at": 6, "edited": false});
            watched(&mut rt, "perm-mia", "md-a2", "the list comes", |s| s.apply(requests_frame(answered)));
            assert!(present(&rt, "crew-approval-place-perm-mia") && present(&rt, "crew-approval-result-perm-mia"));
            assert!(rt.state.crew_ui.approval.sent.is_empty(), "nothing of it is kept");
        }
    }
}

#[test]
fn what_a_member_does_after_the_answer_goes_under_it() {
    for size in SIZES {
        let mut rt = asking(size);
        tap(&mut rt, "crew-approval-send-perm-mia");
        watched(&mut rt, "perm-mia", "md-a2", "a step before the list", |s| step(s, "after", 50.0));
        assert!(top(&rt, "crew-steps-crew-mia-after") > top(&rt, "crew-approval-perm-mia"), "{size:?}");
        assert!(present(&rt, "crew-working-crew-mia"), "the work goes on: {size:?}");
    }
}

#[test]
fn a_refused_answer_leaves_the_same_card_to_press_again() {
    let mut rt = asking(SIZES[0]);
    let answers = |s: &State| -> Vec<u64> {
        s.session.sync.pending.iter().filter(|(_, p)| matches!(p, Pending::Answer(_))).map(|(call, _)| *call).collect()
    };
    tap(&mut rt, "crew-approval-send-perm-mia");
    let call = answers(&rt.state)[0];
    let error = WsError { code: "INTERNAL".into(), message: "the store is busy".into(), details: None };
    watched(&mut rt, "perm-mia", "md-a2", "the answer is refused", |s| s.apply(Output::Reply { call, result: Err(error) }));
    assert!(rt.state.crew_ui.approval.sent.is_empty());
    assert!(present(&rt, "crew-approval-perm-mia"));
    tap(&mut rt, "crew-approval-send-perm-mia");
    assert_eq!(answers(&rt.state).len(), 1, "the second press is an answer too");
}

#[test]
fn a_request_in_a_group_is_drawn_once_too() {
    for size in SIZES {
        let mut s = State::default();
        crew::group_approval_scene(&mut s);
        let pending = ledger(&s);
        let turn = s.crew_ui.approvals.requests[0].turn_id.clone();
        s.crew_ui.approvals.requests.clear();
        let mut rt = runtime_with(s, size);
        rt.settle_all();
        rt.frame(FRAME);
        let mut pending = pending;
        pending[0]["turnId"] = json!(turn);
        watched(&mut rt, "perm-raka", "md-t-nina", "the request arrives", |s| s.apply(requests_frame(pending)));
    }
}

/// The reply is followed by one tool call.
fn steps_scene(s: &mut State) {
    crew::simple_scene(s);
    step(s, "send", 5.0);
}

#[test]
fn a_streaming_reply_is_never_covered_by_its_steps() {
    stream_above(steps_scene, "crew-steps-crew-mia-send");
}

#[test]
fn one_step_reads_as_one_step() {
    let mut s = State::default();
    steps_scene(&mut s);
    let rt = runtime_with(s, SIZES[0]);
    assert!(present(&rt, "crew-steps-crew-mia-send"));
    let label = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.label)
    };
    assert_eq!(
        label("crew-steps-crew-mia-send").as_deref(),
        Some("What I did, 1 step")
    );
    assert_eq!(
        label("crew-steps-crew-mia-search").as_deref(),
        Some("What I did, 2 steps")
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("What I did · 1 step"))
    );
}

struct Column {
    growth: bool,
    words: usize,
}

fn column(s: &Column, _cx: &mut Cx<Column>) -> El {
    let rows = col()
        .key("rows")
        .w(200.0)
        .gap(20.0)
        .child(
            col()
                .key("reply")
                .w_full()
                .child(text(words(s.words)).wrap()),
        )
        .child(text("next").key("next"));
    if s.growth {
        rows.growth(rune::GrowthSpec::default())
    } else {
        rows
    }
}

/// The cause, on its own: the row below a plain column's growing text glides to its new place
/// over words that already drew. Also shows that `drawn` sees the overlap.
#[test]
fn a_plain_column_covers_new_lines_and_a_growth_stack_does_not() {
    for growth in [false, true] {
        let mut rt = Runtime::new(
            Column { growth, words: 4 },
            column,
            (400.0, 600.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(FRAME);
        rt.update(|s, _| s.words = 60);
        rt.frame(0.0);
        let covered = top(&rt, "next") < drawn(&rt, "reply").0 - 0.5;
        assert_eq!(covered, !growth, "growth stack: {growth}");
    }
}

/// The time of Mia's first step can be the same as that of the message, or before it, when the two are
/// from different clocks. The step answers the message all the same.
#[test]
fn a_step_that_began_at_once_stands_under_the_message_it_answers() {
    for size in SIZES {
        let mut s = State::default();
        crew::simple_scene(&mut s);
        let messages = s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat");
        for (message, seq) in messages.iter_mut().zip([1.0, 2.0, 5.0, 6.0, 8.0]) {
            message.seq = Some(seq);
        }
        let tools = s.session.chat.acp.tool_calls.get_mut("crew-mia").expect("the steps");
        for (tool, seq) in tools.iter_mut().zip([3, 4, 7]) {
            tool.insert("seq".into(), json!(seq));
        }
        tools[2].insert("timestamp".into(), json!(2.9));

        let rt = runtime_with(s, size);
        let step = top(&rt, "crew-steps-crew-mia-draft");
        assert!(top(&rt, "crew-message-u2") < step, "{size:?}: under the message");
        assert!(step < top(&rt, "crew-message-a2"), "{size:?}: with the answer");
        assert!(top(&rt, "crew-steps-crew-mia-search") < top(&rt, "crew-message-u2"), "{size:?}: the earlier steps stay");
    }
}
