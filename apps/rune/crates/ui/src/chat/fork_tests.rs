use model::acp;
use rune::{Cx, El, Env, Runtime};
use serde_json::json;

use super::*;
use crate::chat::{Lenses, transcript_on};
use crate::markdown::Hooks;

#[derive(Default)]
struct S {
    acp: acp::State,
    reader: Reader,
    phone: bool,
    /// None offers nothing, else whether a fork is being made.
    offer: Option<bool>,
    started: Vec<(String, String)>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let lenses = Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |_, _| {},
        stop_subagent: |_: &mut S, _, _| {},
        open_file: |_: &mut S, _, _, _| {},
        agent_glyph: |_, _, _, _, _, _| rune::el(),
        session_glyph: |_, _, _, _| rune::el(),
        edit_message: |_, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| false,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |_| {},
    };
    let offer = s.offer.map(|busy| ForkOffer {
        points: s.acp.fork_points("c1"),
        busy,
        start: |s: &mut S, session, id| s.started.push((session.to_owned(), id.to_owned())),
    });
    s.reader.offer_fork("c1", offer);
    transcript_on(theme::tokens("termul", true), s, "c1", lenses, Hooks::default(), s.phone)
}

fn chat(phone: bool, offer: Option<bool>) -> Runtime<S> {
    let mut s = S { phone, offer, ..S::default() };
    let messages = ["user", "agent", "user"]
        .iter()
        .enumerate()
        .map(|(n, role)| {
            serde_json::from_value(json!({
                "id": format!("turn:{n}"), "role": role, "streaming": false, "timestamp": n as f64 * 1000.0, "seq": n as f64,
                "blocks": [{ "type": "text", "text": format!("Message {n}") }],
            }))
            .unwrap()
        })
        .collect();
    s.acp.messages.insert("c1".into(), messages);
    let mut rt = Runtime::new(s, view, (800.0, 600.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn present(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn tap(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn set(rt: &mut Runtime<S>, offer: Option<bool>) {
    rt.update_if(|s, _| {
        s.offer = offer;
        true
    });
    settle(rt);
}

#[test]
fn a_later_message_offers_edit_from_here() {
    let mut rt = chat(false, None);
    assert!(!present(&rt, "message-fork-turn:2"));
    set(&mut rt, Some(false));
    assert!(!present(&rt, "message-fork-turn:0"), "nothing comes before the first message");
    assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some("Edit")), "Edit stays");
    assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some(EDIT_FROM_HERE)));
    tap(&mut rt, "message-fork-turn:2");
    assert_eq!(rt.state.started, [("c1".to_owned(), "turn:2".to_owned())]);

    set(&mut rt, Some(true));
    tap(&mut rt, "message-fork-turn:2");
    assert_eq!(rt.state.started.len(), 1, "one fork at a time");
    set(&mut rt, None);
    assert!(!present(&rt, "message-fork-turn:2"));
}

#[test]
fn the_phone_row_keeps_its_buttons() {
    assert!(!present(&chat(true, Some(false)), "message-fork-turn:2"));
}
