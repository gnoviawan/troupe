//! Those who read a message of a group and decide whether to answer: one row for all, which gives its
//! place to whoever answers and is stopped with one press.

use std::cell::OnceCell;
use std::collections::BTreeSet;

use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use super::ROW;
use crate::crew::code_scenes::group_tab;
use crate::crew::deciding_scenes as scenes;
use crate::crew::group_transcript::place;
use crate::crew::room_scenes::{message, show, turn};
use crate::crew_rooms_tests::{at_end, rect, rest, scene, update, update_in_place};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (320.0, 640.0);
const STOP: &str = "crew-group-deciding-stop";
const STEPS: &str = "crew_turn_steps";
type Scene = fn(&mut State);

fn live(of: Scene) -> State {
    let mut s = scene(of);
    s.session.status = client::link::Status::Live;
    s.session.sync.sent.clear();
    draws(&mut s, true);
    s
}

/// Whether the computer draws emoji, whatever fonts the one has that runs this.
fn draws(s: &mut State, signs: bool) {
    s.crew_ui.talk.draws_signs = OnceCell::from(signs);
}

fn drawn(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(of), size);
    update(&mut rt, |_| {});
    rt
}

/// [`drawn`] where motion is reduced, so each face keeps its first emoji.
fn still(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(of), size);
    rt.set_system_reduced_motion(true);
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

/// What the row is called for who cannot see it, and the emoji in it that show, by the turn.
fn reads(rt: &Runtime<State>) -> (Option<String>, Vec<(String, String)>) {
    let all: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(ROW)).collect();
    let name = all.iter().find(|e| e.role == "status").and_then(|e| e.label.clone());
    let shown = all.iter().filter(|e| e.opacity > 0.5).filter_map(|e| Some((reader(&e.path)?, e.text.clone()?)));
    (name, shown.filter(|(_, sign)| model::crew_signs::all().contains(&sign.as_str())).collect())
}

/// How many of the emoji in the row change, each of a face counted.
fn loops(rt: &Runtime<State>) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.path.contains(ROW) && e.loop_phase.is_some()).count()
}

/// The turn whose face and sign `path` is of.
fn reader(path: &str) -> Option<String> {
    let turn = path.split('/').find_map(|part| part.split_once("reader-"))?.1;
    Some(turn.to_owned())
}

#[test]
fn those_who_read_a_message_are_one_row_of_faces_with_an_emoji_each() {
    for (of, name, count) in [
        (scenes::three as Scene, "Nina, Raka and Mia are reading it", 3),
        (scenes::two, "Nina and Mia are reading it", 2),
        (scenes::many, "8 teammates are reading it", 8),
        (scenes::three_code, "Nina, Raka and Mia are reading it", 3),
        (scenes::many_code, "8 teammates are reading it", 8),
    ] {
        for size in [DESKTOP, PHONE, SMALL] {
            let rt = still(of, size);
            assert_eq!(rows(&rt), ["crew-group-message-m1", ROW], "{size:?}");
            let (called, signs) = reads(&rt);
            assert_eq!(called.as_deref(), Some(name), "{size:?}");
            assert!(in_row(&rt, ROW, "reading it").is_none(), "{size:?}: no sentence");
            let different: BTreeSet<&String> = signs.iter().map(|(_, sign)| sign).collect();
            assert_eq!(different.len(), signs.len(), "{size:?}: {signs:?}");
            let more = (signs.len() < count).then(|| in_row(&rt, ROW, &format!("+{}", count - signs.len())).expect("how many more"));
            assert_eq!(more.is_some(), count == 8 && size != DESKTOP, "{size:?} {name}: {signs:?}");
            let stop = rect(&rt, STOP);
            assert!(stop[0] + stop[2] <= size.0, "{size:?}: {stop:?}");
            // In Code it has a line of its own.
            if let Some([x, y, w, h]) = more
                && (y + h / 2.0 - stop[1] - stop[3] / 2.0).abs() < 10.0
            {
                assert!(x + w <= stop[0], "{size:?}: Stop has its room, {x} {w} {stop:?}");
            }
            let skips = rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|key| key.starts_with("crew-group-skip-")));
            assert!(!skips && present(&rt, STOP), "{size:?}: one button for all");
        }
    }
}

/// On every device, and when the group is opened again.
#[test]
fn a_sign_stays_with_its_turn() {
    let mut rt = still(scenes::three, DESKTOP);
    let before = reads(&rt).1;
    assert_eq!(before.len(), 3);
    assert_eq!(before, reads(&still(scenes::three, PHONE)).1);
    assert_eq!(before, reads(&still(scenes::three_code, DESKTOP)).1);
    // The others keep theirs when one of them has decided.
    update(&mut rt, |s| hears(s, &[heard(2, "Nina", "m1", &quiet(20))], &[]));
    assert_eq!(reads(&rt).1, before[1..]);
}

#[test]
fn where_no_emoji_can_be_drawn_the_words_stay() {
    for (of, size) in [(scenes::three as Scene, DESKTOP), (scenes::three, PHONE), (scenes::three_code, DESKTOP), (scenes::three_code, PHONE)] {
        let mut s = live(of);
        draws(&mut s, false);
        let mut rt = runtime_with(s, size);
        update(&mut rt, |_| {});
        assert!(in_row(&rt, ROW, "Nina, Raka and Mia are reading it").is_some(), "{size:?}");
        assert_eq!(reads(&rt).1, [], "{size:?}");
        // The row is as high either way.
        let (words, signs) = (rect(&rt, ROW), rect(&drawn(of, size), ROW));
        assert_eq!(words, signs, "{size:?}");
    }
}

/// Nobody reads while all of them wait for a place, and an eye would say that they do.
#[test]
fn who_waits_for_another_job_is_named_in_words() {
    let waits = json!({"state": "queued", "waiting": "busy", "waitsFor": "host", "startedAt": null, "finishedAt": null});
    let mut rt = still(scenes::two, DESKTOP);
    update(&mut rt, |s| hears(s, &[heard(2, "Nina", "m1", &with(&waits, 20)), heard(4, "Mia", "m1", &with(&waits, 21))], &[]));
    assert!(in_row(&rt, ROW, "Nina and Mia read it when another job is done").is_some());
    update(&mut rt, |s| hears(s, &[heard(2, "Nina", "m1", &runs(22))], &[]));
    let signs = reads(&rt).1;
    assert_eq!(signs.iter().map(|(turn, _)| turn.as_str()).collect::<Vec<_>>(), ["t-nina", "t-mia"]);
}

fn with(fields: &Value, rev: i64) -> Value {
    let mut out = fields.clone();
    out["rev"] = json!(rev);
    out
}

/// Whatever emoji is in a box, and with no frame for the page while they change.
#[test]
fn the_emoji_change_in_their_place_and_only_where_motion_is_not_reduced() {
    for (of, size) in [(scenes::three as Scene, DESKTOP), (scenes::three, PHONE), (scenes::three_code, DESKTOP)] {
        for still in [false, true] {
            let mut rt = drawn(of, size);
            rt.set_system_reduced_motion(still);
            update(&mut rt, |_| {});
            let places = |rt: &Runtime<State>| -> Vec<[f32; 4]> {
                let parts = rt.elements().into_iter().filter(|e| e.path.contains(ROW) && (e.key.as_deref() == Some("sign") || e.key.as_deref() == Some(STOP)));
                parts.map(|e| e.rect).collect()
            };
            let (before, row, signs) = (places(&rt), rect(&rt, ROW), reads(&rt).1);
            assert_eq!(before.len(), 4, "{size:?}");
            assert_eq!(loops(&rt), if still { 0 } else { 9 }, "{size:?} {still}");
            let mut changed = false;
            for _ in 0..60 {
                rt.frame(0.05);
                assert_eq!((places(&rt), rect(&rt, ROW)), (before.clone(), row), "{size:?} {still}");
                changed |= reads(&rt).1.iter().any(|sign| !signs.contains(sign));
            }
            assert_eq!(changed, !still, "{size:?} {still}");
        }
    }
}

#[test]
fn as_many_stand_in_a_line_as_have_room() {
    use super::fitting;
    assert_eq!([2, 3, 8].map(|count| fitting(f32::INFINITY, count)), [2, 3, 8]);
    assert_eq!([2, 3, 8].map(|count| fitting(300.0, count)), [2, 3, 5]);
    assert_eq!([2, 3, 8].map(|count| fitting(232.0, count)), [2, 3, 4]);
    assert_eq!(fitting(10.0, 8), 1, "one at least");
}

#[test]
fn who_begins_to_write_or_to_work_has_a_row_of_their_own() {
    let mut rt = drawn(scenes::three, DESKTOP);
    update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
    assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-turn-t-raka", ROW]);
    assert_eq!(reads(&rt).0.as_deref(), Some("Nina and Mia are reading it"));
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
    let (who, works) = if asked[1] == "t-mia" { ("Nina is reading it", "t-mia") } else { ("Mia is reading it", "t-nina") };
    assert!(present(&rt, &format!("crew-group-turn-{works}")));
    assert_eq!(reads(&rt).0.as_deref(), Some(who));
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

/// What the person wrote later than the first message.
fn wrote(seq: i64, id: &str, text: &str, at: i64) -> Value {
    let mut message = message(text, &json!([]));
    for (key, value) in [("id", json!(id)), ("seq", json!(seq)), ("rev", json!(seq)), ("at", json!(at))] {
        message[key] = value;
    }
    message
}

/// A talk that is longer than the window, at whose end `names` read a second message.
fn long(s: &mut State, names: &[(i64, &str)]) {
    let asks = wrote(3, "m2", "And what is open for Sunday?", SECOND);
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

/// The same after so many messages that only those near the view are laid out.
fn far(s: &mut State, names: &[(i64, &str)]) {
    let old = (1..=60).map(|n| wrote(n, &format!("f{n}"), &format!("Order {n} is packed."), SECOND - (61 - n) * 60_000));
    let asks = wrote(61, "m2", "And what is open for Sunday?", SECOND);
    let reads = names.iter().map(|(seq, name)| heard(*seq, name, "m2", &runs(*seq)));
    show(s, &old.chain([asks]).chain(reads).collect::<Vec<_>>(), names.len() as u32);
}

fn far_one(s: &mut State) {
    far(s, &[(62, "Mia")]);
}

fn far_three(s: &mut State) {
    far(s, &[(62, "Mia"), (63, "Raka"), (64, "Nina")]);
}

fn far_one_code(s: &mut State) {
    group_tab(s, far_one);
}

fn far_three_code(s: &mut State) {
    group_tab(s, far_three);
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
    let scenes = [one as Scene, one_code, far_one, far_one_code];
    for (of, size) in scenes.into_iter().flat_map(|of| [(of, DESKTOP), (of, PHONE)]) {
        let mut rt = in_place(of, size);
        let (before, row) = (stands(&rt), rect(&rt, ROW));
        update_in_place(&mut rt, |s| hears(s, &[], &[("t-mia", "Only the milk.")]));
        assert!(!present(&rt, ROW));
        let (after, first) = (stands(&rt), rect(&rt, "crew-group-turn-t-mia"));
        assert!((before[1] - after[1]).abs() < 3.0, "{size:?}: {before:?} {after:?}");
        assert!((row[1] - first[1]).abs() < 3.0 && (row[3] - first[3]).abs() < 3.0, "{size:?}: {row:?} {first:?}");
    }
}

/// It is a row like the others there: nothing of it is laid out or changes while it is out of view,
/// and a jump to its place finds it as it was.
#[test]
fn a_long_talk_has_the_row_at_its_end_and_only_there() {
    let scope = model::crew_rooms::scope("shop-team");
    for (of, size) in [(far_three as Scene, DESKTOP), (far_three, PHONE), (far_three_code, DESKTOP), (far_three_code, PHONE)] {
        let mut rt = in_place(of, size);
        assert!(!present(&rt, "crew-group-message-f1"), "{size:?}: only the rows near the view are laid out");
        assert_eq!(reads(&rt).0.as_deref(), Some("Mia, Raka and Nina are reading it"), "{size:?}");
        assert_eq!(loops(&rt), 9, "{size:?}");
        let row = rect(&rt, ROW);
        for _ in 0..400 {
            if present(&rt, "crew-group-message-f1") {
                break;
            }
            rt.wheel(size.0 * 0.55, size.1 * 0.45, 120.0);
            rt.frame(0.016);
        }
        rest(&mut rt);
        assert!(present(&rt, "crew-group-message-f1") && !present(&rt, ROW), "{size:?}");
        assert_eq!(loops(&rt), 0, "{size:?}");
        // Somebody decides while it is out of view.
        update_in_place(&mut rt, |s| hears(s, &[heard(63, "Raka", "m2", &quiet(70))], &[]));
        rt.update(|_, tx| tx.scroll_key_to(place(&scope, ROW), 0.0));
        rest(&mut rt);
        assert!(at_end(&rt), "{size:?}");
        assert_eq!((reads(&rt).0.as_deref(), loops(&rt)), (Some("Mia and Nina are reading it"), 6), "{size:?}");
        let again = rect(&rt, ROW);
        assert!((row[1] - again[1]).abs() < 1.0 && row[3] == again[3], "{size:?}: {row:?} {again:?}");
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

/// They hear a second message while they still read the first one: two turns each, and one face.
#[test]
fn who_reads_two_messages_stands_in_the_row_once() {
    for size in [DESKTOP, PHONE] {
        let mut rt = still(scenes::three, size);
        let again = |seq: i64, name: &str| heard(seq, name, "m2", &json!({"id": format!("t-{}-2", name.to_lowercase()), "state": "queued", "startedAt": null, "finishedAt": null}));
        let second = wrote(6, "m2", "And who closes up?", SECOND);
        update(&mut rt, |s| hears(s, &[second, again(7, "Nina"), again(8, "Raka"), again(9, "Mia")], &[]));
        let (called, signs) = reads(&rt);
        assert_eq!((called.as_deref(), signs.len()), (Some("Nina, Raka and Mia are reading it"), 3), "{size:?}: {signs:?}");
        tap(&mut rt, STOP);
        assert_eq!(stop_of(&rt), [json!({"requestId": "m1"}), json!({"requestId": "m2"})], "{size:?}: for both");
    }
}

/// Who was stopped after the first step has a row with it, until somebody tries it again.
#[test]
fn trying_again_takes_the_place_of_who_was_stopped_after_a_step() {
    for (of, size) in [(scenes::three as Scene, DESKTOP), (scenes::three, PHONE), (scenes::three_code, DESKTOP)] {
        let mut rt = drawn(of, size);
        update(&mut rt, |s| {
            s.crew_rooms_tick();
        });
        let asked = calls(&rt.state, STEPS).pop().expect("the steps of one");
        let id = asked.1["turnId"].as_str().expect("their turn").to_owned();
        let (seq, name) = [(2, "Nina"), (3, "Raka"), (4, "Mia")].into_iter().find(|(_, name)| id == format!("t-{}", name.to_lowercase())).expect("one of the three");
        let step = json!({"id": "s1", "title": "Sheets · read Stok", "kind": "read", "status": "completed", "startedAt": 1});
        update(&mut rt, |s| answer(s, STEPS, Ok(json!({"steps": [step]}))));
        update(&mut rt, |s| hears(s, &[heard(seq, name, "m1", &json!({"rev": 20, "state": "stopped"}))], &[]));
        let old = format!("crew-group-turn-{id}");
        assert_eq!(rows(&rt), ["crew-group-message-m1", old.as_str(), ROW], "{size:?}");
        let again = turn(9, "t-again", name, &json!({"rev": 21, "retryOf": id, "state": "running", "finishedAt": null}));
        update(&mut rt, |s| hears(s, &[again], &[]));
        assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-turn-t-again", ROW], "{size:?}: one row for both");
    }
}

/// Delete names who works, and nobody who only reads a message.
#[test]
fn who_only_reads_is_not_said_to_work_when_the_group_is_deleted() {
    for size in [DESKTOP, PHONE] {
        let mut s = live(scenes::three);
        s.open_group_about("shop-team");
        s.crew_ui.groups.delete = Some("shop-team".into());
        let mut rt = runtime_with(s, size);
        let asks = |rt: &Runtime<State>| rt.elements().into_iter().filter(|e| !e.exiting).find_map(|e| e.text.filter(|text| text.contains("Work under way here stops."))).expect("the question");
        assert!(asks(&rt).starts_with("Work under way"), "{size:?}: {}", asks(&rt));
        update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
        assert!(asks(&rt).starts_with("Raka is working in it now."), "{size:?}: {}", asks(&rt));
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
        rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains("Raka later")))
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
        // An AI writes the sign in more than one way.
        for sign in ["`<pass/>`", "<PASS/>", "< pass/>", "```xml\n<pass/>\n```"] {
            update(&mut rt, |s| {
                let messages = s.session.chat.acp.messages.get_mut("shop-raka").expect("the chat");
                messages.last_mut().expect("the answer").blocks = vec![json!({"type": "text", "text": sign})];
            });
            assert!(has(&rt, "Read it and had nothing to add") && !has(&rt, "pass"), "{size:?}: {sign}");
        }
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
