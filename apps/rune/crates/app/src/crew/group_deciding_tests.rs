//! Those who read a message of a group and decide whether to answer: one row for all, which gives its
//! place to whoever answers and is stopped with one press.

use std::collections::BTreeSet;

use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use super::ROW;
use crate::crew::code_scenes::group_tab;
use crate::crew::deciding_scenes as scenes;
use crate::crew::room_scenes::{message, show, turn};
use crate::crew_rooms_tests::{at_end, rect, rest, scene, update, update_in_place};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const STOP: &str = "crew-group-deciding-stop";
const STEPS: &str = "crew_turn_steps";
type Scene = fn(&mut State);

fn live(of: Scene) -> State {
    let mut s = scene(of);
    s.session.status = client::link::Status::Live;
    s.session.sync.sent.clear();
    s
}

fn drawn(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(of), size);
    update(&mut rt, |_| {});
    rt
}

/// What the host tells of the group next.
fn hears(s: &mut State, entries: &[Value], words: &[(&str, &str)]) {
    let live: Vec<Value> = words.iter().map(|(turn, text)| json!({"turnId": turn, "from": 0, "text": text})).collect();
    s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": entries, "live": live}), true);
}

/// When the second message of [`long`] came, and when it was read.
const SECOND: i64 = 1_797_674_820_000;
const READ: i64 = SECOND + 1_000;

/// A newer copy of the turn of one who heard the message `request`.
fn heard(seq: i64, name: &str, request: &str, fields: &Value) -> Value {
    let mut turn = turn(seq, &format!("t-{}", name.to_lowercase()), name, &json!({"mayPass": true, "requestId": request}));
    if request == "m2" {
        (turn["createdAt"], turn["startedAt"]) = (json!(READ), json!(READ));
    }
    for (key, value) in fields.as_object().expect("fields") {
        turn[key] = value.clone();
    }
    turn
}

fn runs(rev: i64) -> Value {
    json!({"rev": rev, "state": "running", "finishedAt": null})
}

fn quiet(rev: i64) -> Value {
    json!({"rev": rev, "quiet": true})
}

/// What stands in the talk, by key and from the top.
fn rows(rt: &Runtime<State>) -> Vec<String> {
    let talk = ["crew-group-message-", "crew-group-turn-", "crew-group-stopped-", ROW];
    let mut rows: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    rows.retain(|e| e.key.as_deref().is_some_and(|key| key == ROW || talk[..3].iter().any(|of| key.starts_with(of))));
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    let mut keys: Vec<String> = rows.into_iter().filter_map(|e| e.key).collect();
    keys.dedup();
    keys
}

fn in_row(rt: &Runtime<State>, row: &str, words: &str) -> Option<[f32; 4]> {
    let mut all = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(row));
    all.find(|e| e.text.as_deref().is_some_and(|text| text.contains(words))).map(|e| e.rect)
}

#[test]
fn those_who_read_a_message_are_one_row() {
    for size in [DESKTOP, PHONE] {
        for (of, words) in [
            (scenes::three as Scene, "Nina, Raka and Mia are reading it"),
            (scenes::many, "8 teammates are reading it"),
            (scenes::three_code, "Nina, Raka and Mia are reading it"),
        ] {
            let rt = drawn(of, size);
            assert_eq!(rows(&rt), ["crew-group-message-m1", ROW], "{size:?}");
            assert!(in_row(&rt, ROW, words).is_some(), "{size:?} {words}");
            let skips = rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|key| key.starts_with("crew-group-skip-")));
            assert!(!skips && present(&rt, STOP), "{size:?}: one button for all");
        }
    }
}

#[test]
fn who_begins_to_write_or_to_work_has_a_row_of_their_own() {
    let mut rt = drawn(scenes::three, DESKTOP);
    update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
    assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-turn-t-raka", ROW]);
    assert!(in_row(&rt, ROW, "Nina and Mia are reading it").is_some());
    assert!(in_row(&rt, "crew-group-turn-t-raka", "The post is").is_some());

    // The host does not tell of a first step, so the steps of all three are asked for.
    update(&mut rt, |s| {
        s.crew_rooms_tick();
    });
    let asked: Vec<String> = calls(&rt.state, STEPS).into_iter().filter_map(|call| Some(call.1["turnId"].as_str()?.to_owned())).collect();
    let others: BTreeSet<&str> = asked.iter().map(String::as_str).collect();
    assert_eq!(others, BTreeSet::from(["t-mia", "t-nina"]), "Raka writes already");
    let step = json!({"id": "s1", "title": "Sheets · read Stok", "kind": "read", "status": "in_progress", "startedAt": 1});
    update(&mut rt, |s| answer(s, STEPS, Ok(json!({"steps": [step]}))));
    // The last one that was asked about works, and the other one still reads.
    let (reads, works) = if asked[1] == "t-mia" { ("Nina is reading it", "t-mia") } else { ("Mia is reading it", "t-nina") };
    assert!(present(&rt, &format!("crew-group-turn-{works}")));
    assert!(in_row(&rt, ROW, reads).is_some());
    update(&mut rt, |s| {
        s.crew_rooms_tick();
    });
    assert_eq!(calls(&rt.state, STEPS).len(), 2, "not again at once");
    assert!(rt.state.next_look_at_steps().is_some());
}

#[test]
fn one_answer_of_three_is_all_that_stays() {
    for (size, before, after) in [
        (DESKTOP, scenes::three as Scene, scenes::one_answered as Scene),
        (PHONE, scenes::three, scenes::one_answered),
        (DESKTOP, scenes::three_code, scenes::one_answered_code),
    ] {
        let mut rt = drawn(before, size);
        let done = rt.state.crew_ui.rooms.group("shop-team").expect("the room").room.turns().count();
        assert_eq!(done, 3, "Bima had nothing to say");
        update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
        let text = "The post for Friday 10:00 is ready. I still need a photo of the new bag by Thursday.";
        let end = [heard(2, "Nina", "m1", &quiet(11)), heard(3, "Raka", "m1", &json!({"rev": 12, "text": text})), heard(4, "Mia", "m1", &quiet(13))];
        update(&mut rt, |s| hears(s, &end, &[]));
        assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-turn-t-raka"], "{size:?}");
        assert!(rt.state.next_look_at_steps().is_none(), "nobody is looked at any more");
        // No hole where the others stood: it is as if only Raka had been asked.
        let only = drawn(after, size);
        let row = |rt: &Runtime<State>| [rect(rt, "crew-group-message-m1"), rect(rt, "crew-group-turn-t-raka")].map(|[x, _, w, h]| [x, w, h]);
        let gap = |rt: &Runtime<State>| rect(rt, "crew-group-turn-t-raka")[1] - rect(rt, "crew-group-message-m1")[1];
        assert_eq!(row(&rt), row(&only), "{size:?}");
        assert!((gap(&rt) - gap(&only)).abs() < 0.5, "{size:?}: {} {}", gap(&rt), gap(&only));
    }
}

const OLD: &str = "Last week in short. ";

/// A talk that is longer than the window, at whose end `names` read a second message.
fn long(s: &mut State, names: &[(i64, &str)]) {
    let mut asks = message("And what is open for Sunday?", &json!([]));
    for (key, value) in [("id", json!("m2")), ("seq", json!(3)), ("rev", json!(3)), ("at", json!(SECOND))] {
        asks[key] = value;
    }
    let mut entries = vec![message("@Bima how was last week?", &json!(["bima"])), turn(2, "t-old", "Bima", &json!({"text": OLD.repeat(400)})), asks];
    entries.extend(names.iter().map(|(seq, name)| heard(*seq, name, "m2", &runs(*seq))));
    show(s, &entries, names.len() as u32);
}

fn one(s: &mut State) {
    long(s, &[(4, "Mia")]);
}

fn three(s: &mut State) {
    long(s, &[(4, "Mia"), (5, "Raka"), (6, "Nina")]);
}

fn one_code(s: &mut State) {
    group_tab(s, one);
}

fn in_place(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(of), size);
    rest(&mut rt);
    assert!(at_end(&rt), "it opens at its end");
    rt
}

fn stands(rt: &Runtime<State>) -> [f32; 4] {
    rect(rt, "crew-group-message-m2")
}

/// The row is as high as an answer without words yet, so nothing over it moves when it gives its place
/// away at the end of a talk.
#[test]
fn nothing_moves_when_the_first_word_takes_the_row() {
    for (of, size) in [(one as Scene, DESKTOP), (one, PHONE), (one_code, DESKTOP), (one_code, PHONE)] {
        let mut rt = in_place(of, size);
        let (before, row) = (stands(&rt), rect(&rt, ROW));
        update_in_place(&mut rt, |s| hears(s, &[], &[("t-mia", "Only the milk.")]));
        assert!(!present(&rt, ROW));
        let (after, first) = (stands(&rt), rect(&rt, "crew-group-turn-t-mia"));
        assert!((before[1] - after[1]).abs() < 3.0, "{size:?}: {before:?} {after:?}");
        assert!((row[1] - first[1]).abs() < 3.0 && (row[3] - first[3]).abs() < 3.0, "{size:?}: {row:?} {first:?}");
    }
}

#[test]
fn nothing_moves_when_nobody_answers_and_the_lead_steps_in() {
    for size in [DESKTOP, PHONE] {
        let mut rt = in_place(three, size);
        let before = stands(&rt);
        for (seq, name, rev) in [(4, "Mia", 20), (5, "Raka", 21), (6, "Nina", 22)] {
            update_in_place(&mut rt, |s| hears(s, &[heard(seq, name, "m2", &quiet(rev))], &[]));
            assert!((before[1] - stands(&rt)[1]).abs() < 0.5, "{size:?} {name}: {before:?} {:?}", stands(&rt));
        }
        assert!(!present(&rt, ROW), "nobody decides any more");
        let steps_in = turn(7, "t-steps-in", "Nina", &json!({"rev": 23, "requestId": "m2", "state": "running", "createdAt": READ + 9_000, "startedAt": READ + 9_000, "finishedAt": null}));
        update_in_place(&mut rt, |s| hears(s, &[steps_in], &[]));
        assert!(present(&rt, "crew-group-turn-t-steps-in"));
        assert!((before[1] - stands(&rt)[1]).abs() < 3.0, "{size:?}: {before:?} {:?}", stands(&rt));
    }
}

/// The answer before has no Copy for that moment, which would push the message down on a phone.
#[test]
fn nothing_moves_when_all_who_decide_are_stopped() {
    for size in [DESKTOP, PHONE] {
        let mut rt = in_place(three, size);
        let before = stands(&rt);
        let all = [(4, "Mia"), (5, "Raka"), (6, "Nina")].map(|(seq, name)| heard(seq, name, "m2", &json!({"rev": 20 + seq, "state": "stopped"})));
        update_in_place(&mut rt, |s| hears(s, &all, &[]));
        assert!(present(&rt, "crew-group-stopped-t-mia"));
        assert!((before[1] - stands(&rt)[1]).abs() < 3.0, "{size:?}: {before:?} {:?}", stands(&rt));
    }
}

/// The room for Copy is under what stands last, and not between two who answer.
#[test]
fn a_phone_has_no_hole_between_two_who_answer() {
    let mut rt = drawn(scenes::two_answer, PHONE);
    let gap = |rt: &Runtime<State>, over: &str, under: &str| {
        let [_, y, _, h] = rect(rt, over);
        let end = in_row(rt, over, "photo of the new bag").or_else(|| in_row(rt, over, "46 regulars")).map_or(y + h, |[_, y, _, h]| y + h);
        rect(rt, under)[1] - end
    };
    let (raka, mia) = ("crew-group-turn-t-raka", "crew-group-turn-t-mia");
    assert!(gap(&rt, raka, mia) < 30.0 && gap(&rt, mia, ROW) < 30.0, "{} {}", gap(&rt, raka, mia), gap(&rt, mia, ROW));
    update(&mut rt, |s| hears(s, &[heard(2, "Nina", "m1", &quiet(20))], &[]));
    assert!(gap(&rt, raka, mia) < 30.0, "{}", gap(&rt, raka, mia));
}

fn stop_of(rt: &Runtime<State>) -> Vec<Value> {
    calls(&rt.state, "crew_turn_stop").into_iter().map(|call| call.1).collect()
}

#[test]
fn one_press_stops_all_who_decide() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::three, size);
        tap(&mut rt, STOP);
        assert_eq!(stop_of(&rt), [json!({"requestId": "m1"})], "{size:?}: and nobody steps in for them");
        tap(&mut rt, STOP);
        assert_eq!(stop_of(&rt).len(), 1, "{size:?}: once");
        let stopped = json!({"rev": 20, "state": "stopped"});
        let all = [(2, "Nina"), (3, "Raka"), (4, "Mia")].map(|(seq, name)| heard(seq, name, "m1", &stopped));
        update(&mut rt, |s| hears(s, &all, &[]));
        assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-stopped-t-nina"], "{size:?}");
        assert!(in_row(&rt, "crew-group-stopped-t-nina", "Nina, Raka and Mia were stopped before the end.").is_some());
    }
}

#[test]
fn who_writes_already_goes_on_when_the_others_are_stopped() {
    let mut rt = drawn(scenes::three, DESKTOP);
    update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
    tap(&mut rt, STOP);
    assert_eq!(stop_of(&rt), [json!({"turnId": "t-nina"}), json!({"turnId": "t-mia"})]);
}

#[test]
fn who_cannot_stop_has_no_button() {
    let mut s = live(scenes::three);
    s.device_trust.list.current_device_access = Some(troupe_protocol::ws::DeviceAccess::ViewOnly);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, ROW) && !present(&rt, STOP));
}

/// They have read it by the time the next message goes, so that waits for nobody.
#[test]
fn who_only_reads_is_not_busy_under_the_box() {
    let works = |turn: Value| {
        let mut s = live(crew::group_empty_scene);
        s.crew_rooms_activity(&json!({"groups": [{"groupId": "shop-team", "running": 1, "lastAt": 1}], "handoffsRev": 1}));
        hears(&mut s, &[message("What is open?", &json!([])), turn], &[]);
        let rt = runtime_with(s, DESKTOP);
        rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains("Raka when free")))
    };
    assert!(!works(heard(2, "Raka", "m1", &runs(2))));
    assert!(works(turn(2, "t-raka", "Raka", &runs(2))));
}

/// In the teammate's own chat of the group, in Crew and in Code.
#[test]
fn who_had_nothing_to_add_says_so_in_plain_words() {
    for (of, size) in [(crew::work_passed_scene as Scene, DESKTOP), (crew::work_passed_scene, PHONE), (crew::code_work_passed_scene, DESKTOP)] {
        let mut rt = drawn(of, size);
        let has = |rt: &Runtime<State>, words: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)));
        assert!(has(&rt, "Read it and had nothing to add") && !has(&rt, "<pass"), "{size:?}");
        // While it comes, a part of the sign is no word of theirs either.
        update(&mut rt, |s| {
            let messages = s.session.chat.acp.messages.get_mut("shop-raka").expect("the chat");
            let last = messages.last_mut().expect("the answer");
            last.blocks = vec![json!({"type": "text", "text": "<pa"})];
            last.streaming = true;
        });
        assert!(!has(&rt, "<pa") && !has(&rt, "Read it and had nothing to add"), "{size:?}");
    }
}
