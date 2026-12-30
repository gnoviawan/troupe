//! The phone's message actions: a long press or `⋯` opens the actions sheet, and a message in
//! select-text mode shows its hint (Save to Notes, Done) instead of taking the long press.

use model::acp;
use rune::{Cx, El, Env, Runtime};
use serde_json::json;

use super::{Lenses, MessageSheet, Reader, transcript_on};
use crate::markdown::Hooks;

#[derive(Default)]
struct S {
    acp: acp::State,
    reader: Reader,
    phone: bool,
    sheets: Vec<MessageSheet>,
    selection: bool,
    saved: usize,
    exits: usize,
    copied: Option<String>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let lenses = Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |_, _| {},
        stop_subagent: |_: &mut S, _, _| {},
        open_file: |_: &mut S, _, _, _| {},
        agent_glyph: |_, t, agent_id, _, name, size| {
            crate::agent_icon::fallback_view_or_bot(t, crate::agent_icon::AgentIconInput { agent_id: Some(agent_id), name, ..crate::agent_icon::AgentIconInput::default() }, size)
        },
        session_glyph: |_, t, session_id, size| {
            crate::agent_icon::fallback_view(t, crate::agent_icon::AgentIconInput { agent_id: Some(session_id), ..crate::agent_icon::AgentIconInput::default() }, size)
        },
        edit_message: |_, _, _, _| {},
        can_retry: |_, _| true,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |s: &mut S, _, sheet| s.sheets.push(sheet),
        keeps_notes: |_, _| true,
        has_selection: |s: &S, _| s.selection,
        save_selection: |s: &mut S, _| {
            s.saved += 1;
            true
        },
        chat_scope: |_, _| None,
        exit_select: |s: &mut S| {
            s.exits += 1;
            s.reader.exit_select(None);
        },
    };
    let copied = s.copied.clone();
    let hooks = Hooks::<S> {
        copied: Some(std::rc::Rc::new(move |key: &str| copied.as_deref() == Some(key))),
        on_copy: Some(std::rc::Rc::new(|s: &mut S, key: &str, text: String, tx: &mut rune::Tx| {
            tx.copy(text);
            s.copied = Some(key.to_owned());
        })),
        ..Hooks::default()
    };
    transcript_on(theme::tokens("termul", true), s, "c1", lenses, hooks, s.phone)
}

fn chat(phone: bool) -> Runtime<S> {
    let mut s = S { phone, ..S::default() };
    let messages = ["user", "agent", "user", "agent"]
        .iter()
        .enumerate()
        .map(|(n, role)| {
            serde_json::from_value(json!({
                "id": format!("m{n}"), "role": role, "streaming": false, "timestamp": n as f64 * 1000.0, "seq": n as f64,
                "blocks": [{ "type": "text", "text": format!("Message {n}") }],
            }))
            .unwrap()
        })
        .collect();
    s.acp.messages.insert("c1".into(), messages);
    let mut rt = Runtime::new(s, view, (390.0, 800.0), Env::new(true, 1.0));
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

fn right_click(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

#[test]
fn the_phone_row_has_more_which_opens_the_sheet_for_an_earlier_message_too() {
    let mut rt = chat(true);
    assert!(present(&rt, "message-more-m0"), "an earlier user message has ⋯ on the phone");
    tap(&mut rt, "message-more-m0");
    let sheet = rt.state.sheets.last().cloned().expect("a sheet");
    assert_eq!((sheet.message_id.as_str(), sheet.title(), sheet.edit.as_deref()), ("m0", "Message", Some("Message 0")));
    assert!(!present(&chat(false), "message-more-m0"), "the desktop row has no ⋯");
}

#[test]
fn a_long_press_on_a_reply_opens_its_sheet_with_retry() {
    let mut rt = chat(true);
    right_click(&mut rt, "msg-m3");
    let sheet = rt.state.sheets.last().cloned().expect("a long press opens the sheet");
    assert_eq!((sheet.message_id.as_str(), sheet.title(), sheet.retry), ("m3", "Reply", true));
    let mut desktop = chat(false);
    right_click(&mut desktop, "msg-m3");
    assert!(desktop.state.sheets.is_empty(), "the desktop keeps its own context menu");
}

#[test]
fn select_mode_shows_the_hint_and_done_and_save_leave_it() {
    let mut rt = chat(true);
    assert!(!present(&rt, "message-select-hint-m1"));
    rt.update_if(|s, _| s.reader.enter_select("m1"));
    settle(&mut rt);
    assert!(present(&rt, "message-select-hint-m1"), "the hint sits under the message");
    right_click(&mut rt, "msg-m1");
    assert!(rt.state.sheets.is_empty(), "no sheet while selecting");
    tap(&mut rt, "message-select-save-m1");
    assert_eq!(rt.state.saved, 0, "Save to Notes waits for a selection");
    rt.update_if(|s, _| {
        s.selection = true;
        true
    });
    settle(&mut rt);
    tap(&mut rt, "message-select-save-m1");
    assert_eq!((rt.state.saved, rt.state.exits), (1, 1), "saving leaves the mode");
    assert!(!present(&rt, "message-select-hint-m1"));
    rt.update_if(|s, _| s.reader.enter_select("m1"));
    settle(&mut rt);
    tap(&mut rt, "message-select-done-m1");
    assert_eq!(rt.state.exits, 2);
    assert_eq!(rt.state.reader.selecting(), None);
}

#[test]
fn one_message_at_a_time_holds_select_mode() {
    let mut r = Reader::default();
    assert!(r.enter_select("m1"));
    assert!(!r.enter_select("m1"), "again is a no-op");
    assert!(r.enter_select("m3"));
    assert!(!r.exit_select(Some("m1")), "another message cannot end it");
    assert!(r.exit_select(Some("m3")));
    assert!(!r.exit_select(None));
}

#[test]
fn a_reply_sheet_copies_the_whole_turn_and_saves_the_tail_as_shown() {
    let mut s = S { phone: true, ..S::default() };
    let texts = [("user", "Go"), ("agent", "Checking files"), ("agent", "**Done**: see `main.rs`.\n\n```termul-plan\n{\"entries\":[]}\n```\n")];
    let messages = texts
        .iter()
        .enumerate()
        .map(|(n, (role, text))| {
            serde_json::from_value(json!({
                "id": format!("m{n}"), "role": role, "streaming": false, "timestamp": n as f64 * 1000.0, "seq": n as f64,
                "blocks": [{ "type": "text", "text": text }],
            }))
            .unwrap()
        })
        .collect();
    s.acp.messages.insert("c1".into(), messages);
    let mut rt = Runtime::new(s, view, (390.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    tap(&mut rt, "message-more-m2");
    let sheet = rt.state.sheets.last().cloned().expect("the reply's sheet");
    // `turnText`: every agent message of the turn, the plan fence dropped (React's
    // `stripTermulPlanFences` keeps the line breaks before it, and Copy does not trim).
    assert_eq!(sheet.text, "Checking files\n\n**Done**: see `main.rs`.\n\n");
    // `messageExcerpt`: the bubble's text, no Markdown syntax.
    assert_eq!(sheet.excerpt, crate::markdown::Rendered { text: "Done: see main.rs.".into(), is_code: false });
}

#[test]
fn a_message_copy_button_shows_the_copied_tick() {
    let clipboard = rune::clipboard::memory();
    let mut rt = chat(false);
    rt.use_clipboard(&clipboard);
    let key = "copy:message:c1:m3-action";
    assert!(present(&rt, key), "the pinned reply row's Copy button is keyed");
    tap(&mut rt, key);
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("Message 3"));
    assert_eq!(rt.state.copied.as_deref(), Some("copy:message:c1:m3"));
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("Copied"));
}
