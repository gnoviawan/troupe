//! A press in the line of who is at work does what stood there when it was meant, and nothing in the
//! talk moves while the line is open.

use rune::{Key, KeyEvent, Mods, TouchPhase};

use super::super::Fold;
use super::*;
use crate::crew_approval_guard_tests::{look, wait};
use crate::crew_approvals_tests::{ledger, requests_frame};

const SKIP_NINA: &str = "crew-group-skip-t-nina";
const SKIP_LEO: &str = "crew-group-skip-t-leo";

/// The turn of one who was asked by name in the second message of [`long`].
fn named(seq: i64, name: &str, fields: &Value) -> Value {
    let mut turn = heard(seq, name, "m2", fields);
    turn["mayPass"] = json!(false);
    turn
}

fn queued(rev: i64) -> Value {
    json!({"rev": rev, "state": "queued", "waiting": "busy", "waitsFor": "host", "startedAt": null, "finishedAt": null})
}

/// These turns at the end of a talk that is longer than the window.
fn at_its_end(s: &mut State, turns: &[Value]) {
    long(s, &[]);
    hears(s, turns, &[]);
}

fn open(s: &mut State) {
    s.crew_ui.rooms.group_mut("shop-team").at_work = Fold::Open;
}

fn works_and_two_read(s: &mut State) {
    at_its_end(s, &[named(4, "Raka", &runs(4)), heard(5, "Nina", "m2", &runs(5)), heard(6, "Mia", "m2", &runs(6))]);
}

fn works_and_one_waits(s: &mut State) {
    at_its_end(s, &[named(4, "Raka", &runs(4)), named(5, "Nina", &queued(5))]);
}

fn two_wait_in_the_open(s: &mut State) {
    at_its_end(s, &[named(4, "Raka", &runs(4)), named(5, "Nina", &queued(5)), named(6, "Leo", &queued(6))]);
    open(s);
}

fn three_work_in_the_open(s: &mut State) {
    at_its_end(s, &[named(4, "Mia", &runs(4)), named(5, "Raka", &runs(5)), named(6, "Nina", &runs(6))]);
    open(s);
}

fn raka_answers(s: &mut State) {
    hears(s, &[named(4, "Raka", &json!({"rev": 20, "text": "It's posted."}))], &[]);
}

/// Nothing is said of it in the talk, so that Leo's row takes the place of hers.
fn nina_leaves(s: &mut State) {
    hears(s, &[named(5, "Nina", &quiet(20))], &[]);
}

/// The host tells of a change, and the app draws it. That takes no more than three frames.
fn changes(rt: &mut Runtime<State>, change: fn(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    (0..3).for_each(|_| look(rt));
}

fn by_pointer(rt: &mut Runtime<State>, key: &str) {
    click(rt, key);
    rt.frame(0.016);
}

fn by_finger(rt: &mut Runtime<State>, key: &str) {
    let ((x, y), now) = (rt.find(key).unwrap_or_else(|| panic!("no {key}")), rt.clock());
    rt.touch(1, TouchPhase::Started, x, y, now);
    rt.frame(0.016);
    rt.touch(1, TouchPhase::Ended, x, y, now + 0.016);
    rt.frame(0.016);
}

/// What was there, what happens then, and which button is under the pointer after it.
const COMES: [(Scene, &str, fn(&mut State), &str); 3] = [
    (works_and_two_read, TOGGLE, raka_answers, STOP),
    (works_and_one_waits, TOGGLE, raka_answers, SKIP_NINA),
    (two_wait_in_the_open, SKIP_NINA, nina_leaves, SKIP_LEO),
];

#[test]
fn a_button_that_comes_under_the_pointer_takes_no_press_for_a_moment() {
    for (of, was, change, button) in COMES {
        for (size, press) in [(DESKTOP, by_pointer as fn(&mut Runtime<State>, &str)), (PHONE, by_pointer), (PHONE, by_finger)] {
            let mut rt = in_place(of, size);
            wait(&mut rt);
            let [x, y, w, h] = rect(&rt, was);
            changes(&mut rt, change);
            let at = rt.find(button).expect("the button");
            assert!(at.0 > x - 4.0 && at.0 < x + w + 4.0 && at.1 > y && at.1 < y + h, "{button} {size:?}: it is where {was} was, {at:?} {:?}", [x, y, w, h]);
            let shows = rt.presented(button).expect("the button").1;
            press(&mut rt, button);
            assert_eq!(stop_of(&rt), [] as [Value; 0], "{button} {size:?}: the press was for {was}");
            wait(&mut rt);
            assert_eq!(rt.presented(button).expect("the button").1, shows, "{button} {size:?}: it looks the same");
            press(&mut rt, button);
            assert_eq!(stop_of(&rt).len(), 1, "{button} {size:?}");
        }
    }
}

/// Who is at the button with the keyboard did not aim at a place.
#[test]
fn the_keyboard_waits_for_no_button() {
    for (of, _, change, button) in COMES {
        let mut rt = in_place(of, DESKTOP);
        wait(&mut rt);
        changes(&mut rt, change);
        rt.update(|_, tx| tx.focus(button, true));
        rt.frame(0.016);
        rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
        rt.frame(0.016);
        assert_eq!(stop_of(&rt).len(), 1, "{button}");
    }
}

/// Raka and Nina start 12 ms apart, she first, and Mia has to wait. Nobody changes places for it.
#[test]
fn who_reads_keeps_the_place_when_they_start() {
    for size in [DESKTOP, PHONE] {
        let all = |s: &mut State| at_its_end(s, &[(4, "Raka"), (5, "Nina"), (6, "Mia")].map(|(seq, name)| heard(seq, name, "m2", &json!({"rev": seq, "state": "queued", "startedAt": null, "finishedAt": null}))));
        let mut rt = in_place(all, size);
        let faces = |rt: &Runtime<State>| ["face-t-raka", "face-t-nina", "face-t-mia"].map(|key| rect(rt, key)[0]);
        let before = faces(&rt);
        assert!(before.is_sorted(), "{size:?}: {before:?}");
        for (seq, name, at) in [(5, "Nina", 89), (4, "Raka", 101)] {
            let starts = json!({"rev": 20 + seq, "state": "running", "startedAt": READ + at, "finishedAt": null});
            update_in_place(&mut rt, |s| hears(s, &[heard(seq, name, "m2", &starts)], &[]));
            assert_eq!(reads(&rt).as_deref(), Some("Raka, Nina and Mia are reading"), "{size:?}");
            assert_eq!(faces(&rt), before, "{size:?}: {name}");
        }
    }
}

/// Each leaves without a word, and the line closes with the last one.
#[test]
fn nothing_moves_when_nobody_answers_and_the_line_is_open() {
    for size in [DESKTOP, PHONE] {
        let mut rt = in_place(three_work_in_the_open, size);
        assert_eq!(opened(&rt), (3, 0), "{size:?}");
        let before = stands(&rt);
        for (seq, name) in [(4, "Mia"), (5, "Raka"), (6, "Nina")] {
            update_in_place(&mut rt, |s| hears(s, &[named(seq, name, &json!({"rev": 20 + seq, "reaction": "👍"}))], &[]));
            assert!((before[1] - stands(&rt)[1]).abs() < 0.5, "{size:?} {name}: {before:?} {:?}", stands(&rt));
        }
        assert!(!present(&rt, ROW), "nobody is at work any more");
        let steps_in = turn(7, "t-steps-in", "Nina", &json!({"rev": 30, "requestId": "m2", "state": "running", "createdAt": READ + 9_000, "startedAt": READ + 9_000, "finishedAt": null}));
        update_in_place(&mut rt, |s| hears(s, &[steps_in], &[]));
        assert!(present(&rt, "crew-group-works-t-steps-in"));
        assert!((before[1] - stands(&rt)[1]).abs() < 3.0, "{size:?}: {before:?} {:?}", stands(&rt));
    }
}

/// Raka's card stands at the end of a long talk, and three work under it.
fn asks_in_a_long_talk(s: &mut State) {
    order::asks(s);
    let old = turn(3, "t-bima", "Bima", &json!({"rev": 20, "text": OLD.repeat(400)}));
    hears(s, &[old, turn(5, "t-leo", "Leo", &runs(21)), turn(6, "t-nina", "Nina", &runs(22))], &[]);
    let ended = s.crew_ui.rooms.group_mut("shop-team").room.turn("t-bima").and_then(|turn| turn.finished_at).expect("when Bima was done");
    for request in &mut s.crew_ui.approvals.requests {
        request.created_at = ended as u64 + 1_000;
    }
}

/// The card leaves its room under the line. What opens goes into it, and the line stays under the pointer.
#[test]
fn a_press_on_the_line_after_an_approval_does_not_move_the_line() {
    for size in [DESKTOP, PHONE] {
        let mut rt = in_place(asks_in_a_long_talk, size);
        assert!(present(&rt, "crew-approval-perm-raka"), "{size:?}");
        update_in_place(&mut rt, |s| {
            let mut list = ledger(s);
            (list[0]["turnId"], list[0]["state"]) = (json!("crew-t-raka"), json!("answered"));
            list[0]["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
            s.apply(requests_frame(list));
        });
        assert!(!present(&rt, "crew-approval-perm-raka"), "{size:?}");
        let line = rect(&rt, TOGGLE)[1];
        for open in [true, false] {
            click(&mut rt, TOGGLE);
            heights(&mut rt, 48, |rt| {
                let now = rt.presented(TOGGLE).expect("the line").0[1];
                assert!((now - line).abs() < 0.5, "{size:?} {open}: {line} {now}");
            });
            assert_eq!(opened(&rt).0 > 0, open, "{size:?}");
        }
    }
}

/// With or without the steps, and without the teammate's chat at hand.
#[test]
fn who_reacts_and_works_and_says_nothing_keeps_a_row() {
    for (worked, detailed) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut s = live(scenes::two);
        let raka = turn(2, "t-raka", "Raka", &json!({"reaction": "👍", "worked": worked}));
        show(&mut s, &[message("@Raka order more milk.", &json!(["raka"])), raka], 0);
        s.crew.detailed = detailed;
        let rt = runtime_with(s, DESKTOP);
        let says = in_row(&rt, "crew-group-turn-t-raka", "Raka finished without a message.").is_some();
        assert_eq!(says, worked, "detailed {detailed}");
    }
}
