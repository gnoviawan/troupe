//! The user-message marks: which show, how they follow the pointer, and where a press goes.

use model::acp;
use rune::{Cx, El, Env, Runtime};
use serde_json::json;

use super::{Place, lit, message_at};
use crate::chat::{Lenses, Reader, transcript_on};
use crate::markdown::Hooks;

#[derive(Default)]
struct S {
    acp: acp::State,
    reader: Reader,
    phone: bool,
    noted: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let lenses = Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |_, _| {},
        stop_subagent: |_, _, _| {},
        open_file: |_, _, _, _| {},
        agent_glyph: |_, _, _, _, _, _| rune::el(),
        session_glyph: |_, _, _, _| rune::el(),
        edit_message: |_, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
        note_flash: |_, _| None,
        note_marks: |s: &S, _| if s.noted { [("m1".to_owned(), model::notes::NoteColor::Neutral)].into() } else { Default::default() },
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| false,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |_| {},
    };
    transcript_on(theme::tokens("termul", true), s, "c1", lenses, Hooks::default(), s.phone)
}

fn state(turns: usize) -> S {
    let mut s = S::default();
    let messages = (0..turns * 2)
        .map(|n| {
            let (role, words) = if n % 2 == 0 { ("user", format!("Question {}", n / 2)) } else { ("agent", "A line of the answer.\n\n".repeat(12)) };
            serde_json::from_value(json!({
                "id": format!("m{n}"), "role": role, "streaming": false, "timestamp": n as f64 * 1000.0, "seq": n as f64,
                "blocks": [{ "type": "text", "text": words }],
            }))
            .unwrap()
        })
        .collect();
    s.acp.messages.insert("c1".into(), messages);
    s
}

fn open(s: S, w: f32) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, (w, 600.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn rect(rt: &Runtime<S>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect)
}

/// The middle of the strip at message `n` of `count`.
fn at(rt: &Runtime<S>, n: usize, count: usize) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, "chat-marks-c1").expect("the marks show");
    (x + w / 2.0, y + super::REACH + (h - 2.0 * super::REACH) * n as f32 / (count - 1) as f32)
}

fn pill(rt: &Runtime<S>) -> Option<f32> {
    rt.presented("chat-marks-pill-c1").map(|(r, ..)| r[1] + r[3] / 2.0)
}

/// How much of mark `n` shows: its line's right edge past the clip's left.
fn width(rt: &Runtime<S>, n: usize) -> f32 {
    let mark = format!("chat-mark-c1-{n}");
    let clip = rt.presented(&mark).expect("the mark").0;
    let line = rt.presented(&format!("{mark}/line")).expect("its line").0;
    line[0] + line[2] - clip[0]
}

fn label(rt: &Runtime<S>) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("chat-marks-c1")).and_then(|e| e.label.map(|l| l.to_string())).expect("a name")
}

#[test]
fn a_mark_per_user_message_and_none_where_they_have_no_room() {
    assert!(rect(&open(state(8), 1200.0), "chat-mark-c1-7").is_some());
    assert!(rect(&open(state(8), 1200.0), "chat-mark-c1-8").is_none(), "agent replies have none");
    assert!(rect(&open(state(1), 1200.0), "chat-marks-c1").is_none(), "one message has nowhere to jump");
    assert!(rect(&open(S { phone: true, ..state(8) }, 1200.0), "chat-marks-c1").is_none(), "nor has the phone");
    assert!(rect(&open(S { noted: true, ..state(8) }, 700.0), "chat-marks-c1").is_none(), "a narrow chat with notes keeps the notes rail");

    let narrow = open(state(8), 700.0);
    let [x, _, w, _] = rect(&narrow, "chat-marks-c1").expect("a narrow chat has them in its padding");
    assert!(x + w <= 21.0 + 0.5, "clear of the messages: {}", x + w);
    let [x, ..] = rect(&open(S { noted: true, ..state(8) }, 1200.0), "chat-marks-c1").unwrap();
    assert!(x >= super::NOTES_RAIL, "beside the notes rail: {x}");
}

#[test]
fn the_marks_and_the_pill_glide_after_the_pointer() {
    let mut rt = open(state(8), 1200.0);
    assert_eq!(pill(&rt), None);
    let (x, y) = at(&rt, 2, 8);
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(label(&rt), "Jump to message: Question 2");
    let widths: Vec<f32> = (0..8).map(|n| width(&rt, n).round()).collect();
    assert_eq!(widths, [14.0, 20.0, 32.0, 20.0, 14.0, 12.0, 12.0, 12.0]);
    let from = pill(&rt).expect("the pill shows");
    assert!((from - y).abs() < 1.0, "level with its mark");

    let (x, y) = at(&rt, 5, 8);
    rt.pointer_move(x, y);
    let mut seen = Vec::new();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
        seen.push((pill(&rt).expect("it stays mounted"), width(&rt, 5)));
    }
    assert!(seen.windows(2).all(|p| p[1].0 >= p[0].0 - 0.01 && p[1].1 >= p[0].1 - 0.01), "steadily, both: {seen:?}");
    let between = seen.iter().filter(|(p, w)| *p > from + 1.0 && *p < y - 1.0 && *w > 13.0 && *w < 31.0).count();
    assert!(between >= 3, "through frames in between: {seen:?}");
    assert!((seen[29].0 - y).abs() < 1.0 && (seen[29].1 - 32.0).abs() < 0.5);

    rt.pointer_move(600.0, 300.0);
    settle(&mut rt);
    assert_eq!(pill(&rt), None, "gone with the pointer");
    assert!((width(&rt, 5) - 12.0).abs() < 0.5);
}

#[test]
fn a_press_scrolls_to_the_message_and_lights_its_mark() {
    let mut rt = open(state(12), 1200.0);
    let last = rt.state.reader.marks.lit["c1"].clone();
    assert_eq!(last.end, 12, "a chat opens at its end");
    let (x, y) = at(&rt, 3, 12);
    rt.pointer_move(x, y);
    settle(&mut rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    settle(&mut rt);
    let [_, top, _, h] = rect(&rt, "msg-m6").expect("its message is drawn");
    assert!(top >= 0.0 && top + h <= 600.0, "on screen: {top} {h}");
    assert!(rt.state.reader.marks.lit["c1"].contains(&3));
    assert!(rt.state.reader.is_away("c1"), "the live edge lets go");
}

#[test]
fn sliding_with_the_button_held_goes_to_where_it_is_let_go() {
    let mut rt = open(state(12), 1200.0);
    let (x, y) = at(&rt, 9, 12);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    let (x, y) = at(&rt, 1, 12);
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(label(&rt), "Jump to message: Question 1", "the pill follows a held press");
    rt.pointer_up(x, y);
    settle(&mut rt);
    settle(&mut rt);
    let [_, top, ..] = rect(&rt, "msg-m2").expect("its message is drawn");
    assert!((0.0..600.0).contains(&top));
}

#[test]
fn a_selection_dragged_over_the_marks_leaves_them_alone() {
    let mut rt = open(state(8), 1200.0);
    rt.pointer_move(600.0, 300.0);
    rt.pointer_down(600.0, 300.0);
    let (x, y) = at(&rt, 2, 8);
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(pill(&rt), None);
}

#[test]
fn the_keyboard_walks_the_marks() {
    let mut rt = open(state(12), 1200.0);
    rt.update_if(|_, tx| {
        tx.focus("chat-marks-c1", true);
        true
    });
    settle(&mut rt);
    let press = |rt: &mut Runtime<S>, key| {
        rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
        settle(rt);
    };
    press(&mut rt, rune::Key::Home);
    press(&mut rt, rune::Key::Down);
    assert_eq!(label(&rt), "Jump to message: Question 1");
    assert!(pill(&rt).is_some());
    press(&mut rt, rune::Key::Enter);
    settle(&mut rt);
    assert!(rect(&rt, "msg-m2").is_some_and(|r| (0.0..600.0).contains(&r[1])));
    press(&mut rt, rune::Key::Escape);
    assert_eq!(pill(&rt), None);
}

#[test]
fn older_messages_paged_in_above_leave_the_selection_on_its_message() {
    let mut rt = open(state(4), 1200.0);
    rt.update_if(|_, tx| {
        tx.focus("chat-marks-c1", true);
        true
    });
    settle(&mut rt);
    rt.key(rune::KeyEvent { key: rune::Key::End, mods: rune::Mods::default() });
    settle(&mut rt);
    assert_eq!(label(&rt), "Jump to message: Question 3");
    let prepend = |s: &mut S| {
        let older = json!({ "id": "p0", "role": "user", "streaming": false, "timestamp": -1.0, "seq": -1.0, "blocks": [{ "type": "text", "text": "Older" }] });
        let mut messages = s.acp.messages.get("c1").cloned().unwrap();
        messages.insert(0, serde_json::from_value(older).unwrap());
        s.acp.messages.insert("c1".into(), messages);
    };
    rt.update_if(|s, _| {
        prepend(s);
        true
    });
    settle(&mut rt);
    assert!(rect(&rt, "chat-mark-c1-4").is_some(), "the older message has its mark");
    assert_eq!(label(&rt), "Jump to message: Question 3");
}

#[test]
fn a_long_chat_shares_marks_but_reaches_every_message() {
    let place = Place::of([1200.0, 600.0], 400, false).unwrap();
    assert_eq!(place.height, 360.0);
    assert_eq!((place.marks, place.mark_of(0, 400), place.mark_of(399, 400)), (73, 0, 72));
    let h = place.height + 2.0 * super::REACH;
    assert_eq!((message_at(-5.0, h, 400), message_at(h + 5.0, h, 400)), (0, 399));
    let reached: std::collections::BTreeSet<usize> = (0..=(h as usize * 4)).map(|q| message_at(q as f32 / 4.0, h, 400)).collect();
    assert_eq!(reached.len(), 400);
}

#[test]
fn a_turn_is_lit_while_any_of_it_shows() {
    let sent = [0, 3, 6];
    assert_eq!(lit(&sent, &(4..5), 9), 1..2, "only the middle of its reply shows");
    assert_eq!(lit(&sent, &(2..4), 9), 0..2);
    assert_eq!(lit(&sent, &(6..9), 9), 2..3);
    assert_eq!(lit(&sent, &(0..0), 9), 0..0);
    assert_eq!(lit(&[2], &(0..1), 9), 0..0, "before the first message");
}
