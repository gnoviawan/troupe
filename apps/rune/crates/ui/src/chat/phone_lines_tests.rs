//! The lines a press unfolds in a turn, on the phone: 44-point targets at its 15-point text, and
//! a folded turn no longer than on the desktop. The desktop keeps its 28 and 12.

use rune::{Cx, El, Runtime};
use serde_json::{Value, json};

use super::agents_tray_view_tests::{S, obj, settled};
use super::past_agents_tests::{at, chat, desktop, find, message, phone, press, run_as};

type Object = model::acp::types::Object;
type View = fn(&S, &mut Cx<S>) -> El;

const HEADER: &str = "activity-toggle-activity:u1";

fn tool(id: &str, seq: f64) -> Object {
    obj(json!({ "toolCallId": id, "kind": "read", "title": "Read a.rs", "status": "completed", "seq": seq, "timestamp": seq * 1000.0 }))
}

fn thought(id: &str, seq: f64) -> Value {
    message(id, "thought", seq)
}

/// A finished turn: thoughts alone, narration, a run of tool calls with a thought, a subagent.
fn turn(view: View, width: f32) -> Runtime<S> {
    let later = vec![thought("th1", 1.5), message("n1", "agent", 2.0), thought("th2", 3.5), message("n2", "agent", 5.0), message("done", "agent", 8.0), message("u2", "user", 50.0)];
    let mut rt = run_as(chat(vec![tool("t1", 3.0), tool("t2", 4.0), settled("a", 6.0, "completed")], later), view, width);
    if find(&rt, "run-t1-toggle").is_none() {
        press(&mut rt, HEADER);
    }
    rt
}

fn size(rt: &Runtime<S>, words: &str) -> f32 {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).and_then(|e| e.text_style).unwrap_or_else(|| panic!("no {words}")).size
}

fn name(rt: &Runtime<S>, key: &str) -> String {
    at(rt, key).label.unwrap_or_else(|| panic!("{key} has no name"))
}

#[test]
fn every_line_of_a_turn_is_a_44_point_target_at_the_phones_text_size() {
    for (view, width, height, text) in [(desktop as View, 800.0, 28.0, 12.0), (phone, 390.0, 44.0, 15.0), (phone, 320.0, 44.0, 15.0)] {
        let rt = turn(view, width);
        let lines = [HEADER, "thought-th1-toggle", "run-t1-toggle", "agents-a-toggle"];
        for key in lines {
            assert_eq!(at(&rt, key).rect[3], height, "{key} at {width}");
        }
        for words in [name(&rt, HEADER), "Thought".to_owned(), name(&rt, "run-t1-toggle"), name(&rt, "agents-a-toggle")] {
            assert_eq!(size(&rt, &words), text, "{words} at {width}");
        }
        for pair in lines.windows(2) {
            let (above, below) = (at(&rt, pair[0]).rect, at(&rt, pair[1]).rect);
            assert!(above[1] + above[3] <= below[1] + 0.01, "{pair:?} at {width} overlap: {above:?} {below:?}");
        }
    }
}

#[test]
fn a_folded_turn_is_as_long_on_the_phone_as_on_the_desktop() {
    let length = |view: View, width: f32| {
        let mut rt = turn(view, width);
        press(&mut rt, HEADER);
        assert!(find(&rt, "run-t1-toggle").is_none(), "folded");
        let words = |text: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(text)).unwrap_or_else(|| panic!("no {text}")).rect;
        let (header, reply) = (at(&rt, HEADER).rect, words("done"));
        reply[1] - (header[1] + header[3] / 2.0)
    };
    assert_eq!(length(phone, 390.0), length(desktop, 800.0));
}

#[test]
fn thinking_opens_at_the_phones_text_size() {
    for (view, width, text) in [(desktop as View, 800.0, 12.0), (phone, 390.0, 15.0)] {
        let mut rt = turn(view, width);
        press(&mut rt, "thought-th1-toggle");
        assert_eq!(size(&rt, "th1"), text, "at {width}");
    }
}

/// What a run changed is the number people look for: on a narrow screen its words are cut and the line counts stay.
#[test]
fn a_narrow_run_line_cuts_its_words_before_its_line_counts() {
    let call = |id: &str, kind: &str, seq: f64| {
        obj(json!({ "toolCallId": id, "kind": kind, "title": format!("{kind} it"), "status": "completed", "seq": seq, "timestamp": seq * 1000.0,
            "content": if kind == "edit" { json!([{ "type": "diff", "path": "/w/a.rs", "oldText": "a\n", "newText": "b\nc\nd\n" }]) } else { json!([]) } }))
    };
    let tools = ["read", "edit", "execute", "search", "fetch"].iter().enumerate().map(|(n, kind)| call(&format!("t{n}"), kind, 3.0 + n as f64)).collect();
    let later = vec![message("n1", "agent", 2.0), message("done", "agent", 20.0), message("u2", "user", 50.0)];
    let mut rt = run_as(chat(tools, later), phone, 240.0);
    press(&mut rt, HEADER);
    let toggle = at(&rt, "run-t0-toggle");
    // The turn's own line has counts too: these are the ones on the run's line.
    let on_line = |e: &rune::ElementInfo| e.rect[1] >= toggle.rect[1] && e.rect[1] < toggle.rect[1] + toggle.rect[3];
    let text = |end: &str| {
        let ends = |e: &rune::ElementInfo| e.text.as_deref().is_some_and(|t| t.ends_with(end));
        rt.elements().into_iter().find(|e| on_line(e) && ends(e)).unwrap_or_else(|| panic!("no {end} on the line"))
    };
    let (words, added, removed) = (text(toggle.label.as_deref().expect("a name")), text("+3"), text("\u{2212}1"));
    assert!(words.text_cut, "the words are cut: {:?}", words.text);
    assert!(!added.text_cut && !removed.text_cut, "the counts are whole");
    assert!(words.rect[0] + words.rect[2] <= added.rect[0], "and clear of the words: {:?} {:?}", words.rect, added.rect);
    assert!(removed.rect[0] + removed.rect[2] <= toggle.rect[0] + toggle.rect[2] + 0.5, "and inside the line: {:?} {:?}", removed.rect, toggle.rect);
}
