//! Cached transcript rows: a commit that changes nothing a message row shows builds no row, and
//! each thing a row does show (its text while streaming, a picture landing, the theme, Retry, a
//! Copied tick, select mode) builds that row again, with no stale-region warning.

use std::cell::Cell;
use std::rc::Rc;

use model::acp;
use model::notes::NoteColor;
use rune::{Cx, El, Env, Image, Runtime};
use serde_json::json;

use super::{Lenses, Reader, transcript_on};
use crate::markdown::{Hooks, probe};

#[derive(Default)]
struct S {
    acp: acp::State,
    reader: Reader,
    phone: bool,
    dark: bool,
    retry: bool,
    picture: Option<Image>,
    copied: Option<String>,
    flash: Option<(String, NoteColor)>,
    marks: std::collections::HashMap<String, NoteColor>,
    ticks: usize,
    views: Cell<usize>,
    /// The pane the transcript is drawn in, which the table full view's handler captures.
    pane: String,
    zoomed_from: Option<String>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    s.views.set(s.views.get() + 1);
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
        can_retry: |s: &S, _| s.retry,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
        note_flash: |s: &S, _| s.flash.clone(),
        note_marks: |s: &S, _| s.marks.clone(),
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| true,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |s: &mut S| {
            s.reader.exit_select(None);
        },
    };
    let copied = s.copied.clone();
    let picture = s.picture.clone();
    let pane = s.pane.clone();
    let hooks = Hooks::<S> {
        on_table_zoom: Rc::new(move |s: &mut S, _table: crate::markdown::ZoomedTable| s.zoomed_from = Some(pane.clone())),
        scope: Rc::from(s.pane.as_str()),
        copied: Some(Rc::new(move |key: &str| copied.as_deref() == Some(key))),
        on_copy: Some(Rc::new(|s: &mut S, key: &str, _text: String, _tx: &mut rune::Tx| s.copied = Some(key.to_owned()))),
        images: Rc::new(move |_src: &str| picture.clone()),
        ..Hooks::default()
    };
    transcript_on(theme::tokens("termul", s.dark), s, "c1", lenses, hooks, s.phone)
}

fn message(id: &str, role: &str, text: &str, seq: f64) -> acp::types::ChatMessage {
    serde_json::from_value(json!({
        "id": id, "role": role, "streaming": false, "timestamp": seq * 1000.0, "seq": seq,
        "blocks": [{ "type": "text", "text": text }],
    }))
    .unwrap()
}

fn open(s: S, messages: Vec<acp::types::ChatMessage>, tools: Vec<acp::types::Object>) -> Runtime<S> {
    let mut s = s;
    s.acp.messages.insert("c1".into(), messages);
    s.acp.tool_calls.insert("c1".into(), tools);
    let mut rt = Runtime::new(s, view, (700.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

/// Two turns, each a user message and a reply.
fn chat(s: S) -> Runtime<S> {
    let messages = ["user", "agent", "user", "agent"].iter().enumerate().map(|(n, role)| message(&format!("m{n}"), role, &format!("Message {n}"), n as f64)).collect();
    open(s, messages, Vec::new())
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

/// Runs `f` and settles; returns how many cached rows built again.
fn builds_after(rt: &mut Runtime<S>, f: impl FnOnce(&mut S)) -> usize {
    let before = probe::builds();
    rt.update(|s, _| f(s));
    settle(rt);
    probe::builds() - before
}

fn texts(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn labelled(rt: &Runtime<S>, label: &str) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.label.as_deref() == Some(label)).count()
}

fn tap(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn no_stale_rows() {
    assert_eq!(rune::memo::region_warnings(), Vec::<String>::new());
}

/// `no_stale_rows` proves nothing while Rune's region check is off (`apps/rune/.cargo/config.toml`).
#[test]
fn a_region_that_misses_a_change_is_reported() {
    fn view(s: &Cell<u32>, _: &mut Cx<Cell<u32>>) -> El {
        let shown = s.get();
        rune::col().child(rune::memo::region("stale", || rune::text(shown.to_string())))
    }
    let mut rt = Runtime::new(Cell::new(1), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| s.set(2));
    rt.frame(1.0 / 60.0);
    let warnings = rune::memo::region_warnings();
    assert!(warnings.iter().any(|w| w.contains("\"stale\"")), "{warnings:?}");
}

#[test]
fn a_commit_that_changes_nothing_a_row_shows_builds_no_row() {
    let mut rt = chat(S::default());
    let views = rt.state.views.get();
    assert_eq!(builds_after(&mut rt, |s| s.ticks += 1), 0);
    assert!(rt.state.views.get() > views, "the view ran again");
    assert!(texts(&rt).contains(&"Message 3".to_owned()));
    no_stale_rows();
}

#[test]
fn a_streaming_token_builds_only_the_streaming_row_and_its_last_segment() {
    let mut reply = message("a1", "agent", "First paragraph.\n\n```rust\nfn a() {}\n```\n\nTail", 2.0);
    reply.streaming = true;
    let mut rt = open(S::default(), vec![message("u1", "user", "Go", 1.0), reply], Vec::new());
    assert_eq!(
        builds_after(&mut rt, |s| {
            let reply = &mut s.acp.messages.get_mut("c1").unwrap()[1];
            reply.blocks = vec![json!({ "type": "text", "text": "First paragraph.\n\n```rust\nfn a() {}\n```\n\nTail grows" })];
        }),
        1,
        "the streaming row builds; its settled paragraph and code block and the user row do not",
    );
    assert!(texts(&rt).iter().any(|t| t.contains("Tail grows")), "{:?}", texts(&rt));
    assert!(texts(&rt).iter().any(|t| t.contains("First paragraph.")));
    no_stale_rows();
}

#[test]
fn a_picture_that_lands_builds_its_row_again() {
    let mut rt = open(S::default(), vec![message("u1", "user", "Show me", 1.0), message("a1", "agent", "See ![shot](https://img.test/shot.png)", 2.0)], Vec::new());
    assert!(texts(&rt).contains(&"shot".to_owned()), "the alt text stands in for the picture");
    assert_eq!(builds_after(&mut rt, |s| s.picture = Some(picture())), 1);
    assert!(!texts(&rt).contains(&"shot".to_owned()), "the picture replaced the alt text");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.role == "image" && e.label.as_deref() == Some("shot")));
    no_stale_rows();
}

#[test]
fn a_picture_landing_in_a_settled_segment_of_a_paused_stream_builds_its_row_again() {
    let text = |tail: &str| format!("![shot](https://img.test/shot.png)\n\n```\nx\n```\n\n{tail}");
    let mut reply = message("a1", "agent", &text("Tail"), 2.0);
    reply.streaming = true;
    let mut rt = open(S::default(), vec![message("u1", "user", "Show me", 1.0), reply], Vec::new());
    assert_eq!(
        builds_after(&mut rt, |s| s.acp.messages.get_mut("c1").unwrap()[1].blocks = vec![json!({ "type": "text", "text": text("Tail grows") })]),
        1,
        "a token builds the row and reuses the settled segment holding the picture",
    );
    assert!(texts(&rt).contains(&"shot".to_owned()));
    assert_eq!(builds_after(&mut rt, |s| s.picture = Some(picture())), 2, "the row and its picture's segment build again");
    assert!(!texts(&rt).contains(&"shot".to_owned()), "the picture replaced the alt text");
    no_stale_rows();
}

#[test]
fn a_row_drawn_in_another_pane_builds_again_so_its_handlers_name_that_pane() {
    let table = "| a | b |\n|---|---|\n| 1 | 2 |";
    let mut rt = open(S { pane: "left".to_owned(), ..S::default() }, vec![message("u1", "user", "Tabulate", 1.0), message("a1", "agent", table, 2.0)], Vec::new());
    assert_eq!(builds_after(&mut rt, |s| s.pane = "right".to_owned()), 2, "both message rows build for the new pane");
    tap(&mut rt, "table-fullscreen");
    assert_eq!(rt.state.zoomed_from.as_deref(), Some("right"));
    no_stale_rows();
}

#[test]
fn a_theme_switch_builds_every_message_row_in_the_new_colours() {
    let mut rt = chat(S::default());
    let ink = |rt: &Runtime<S>| rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Message 3")).and_then(|e| e.text_color);
    let light = ink(&rt);
    assert_eq!(builds_after(&mut rt, |s| s.dark = true), 4);
    assert_ne!(ink(&rt), light);
    no_stale_rows();
}

#[test]
fn retry_shows_on_each_turn_tail_once_the_chat_offers_it() {
    let mut rt = chat(S::default());
    assert_eq!(labelled(&rt, "Retry"), 0);
    assert_eq!(builds_after(&mut rt, |s| s.retry = true), 2);
    assert_eq!(labelled(&rt, "Retry"), 2);
    no_stale_rows();
}

#[test]
fn a_copied_tick_builds_only_the_row_it_shows_on() {
    let mut rt = chat(S::default());
    let before = probe::builds();
    tap(&mut rt, "copy:message:c1:m3-action");
    assert_eq!(rt.state.copied.as_deref(), Some("copy:message:c1:m3"));
    assert_eq!(probe::builds() - before, 1);
    assert_eq!(labelled(&rt, "Copied"), 1);
    no_stale_rows();
}

#[test]
fn select_mode_builds_the_selected_row_with_its_hint() {
    let mut rt = chat(S { phone: true, ..S::default() });
    assert!(rt.find("message-select-hint-m1").is_none());
    assert_eq!(builds_after(&mut rt, |s| _ = s.reader.enter_select("m1")), 1);
    assert!(rt.find("message-select-hint-m1").is_some());
    no_stale_rows();
}

#[test]
fn a_note_flash_tints_its_row_without_building_it() {
    let mut rt = chat(S::default());
    let t = theme::tokens("termul", false);
    let ink = super::user_chips::note_hue(t, NoteColor::Amber);
    let bordered = |rt: &Runtime<S>| rt.elements().iter().filter(|e| !e.exiting && e.border_color == Some(ink)).count();
    assert_eq!(bordered(&rt), 0);
    assert_eq!(builds_after(&mut rt, |s| s.flash = Some(("m1".to_owned(), NoteColor::Amber))), 0);
    assert_eq!(bordered(&rt), 1);
    no_stale_rows();
}

#[test]
fn a_note_mark_tints_its_row_without_building_it() {
    let mut rt = chat(S::default());
    let t = theme::tokens("termul", false);
    let ink = super::user_chips::note_hue(t, NoteColor::Amber);
    let tinted = |rt: &Runtime<S>| rt.elements().iter().filter(|e| !e.exiting && e.fill == ink.alpha(0.06)).count();
    assert_eq!(tinted(&rt), 0);
    assert_eq!(builds_after(&mut rt, |s| s.marks = [("m1".to_owned(), NoteColor::Amber)].into()), 0);
    assert_eq!(tinted(&rt), 1, "the marked row wears the note tint");
    no_stale_rows();
}

#[test]
fn opening_a_turn_shows_its_steps_and_builds_no_message_row() {
    let messages = vec![message("u1", "user", "How?", 1.0), message("a1", "agent", "Reading first.", 3.0), message("a2", "agent", "Done", 5.0)];
    let tools = vec![serde_json::from_value(json!({ "toolCallId": "read", "title": "read", "status": "completed", "seq": 2.0, "timestamp": 2000.0 })).unwrap()];
    let mut rt = open(S::default(), messages, tools);
    assert!(rt.find("activity-body-activity:u1").is_none(), "a finished turn starts folded");
    let before = probe::builds();
    tap(&mut rt, "activity-toggle-activity:u1");
    assert!(rt.find("activity-body-activity:u1").is_some());
    assert_eq!(probe::builds() - before, 0);
    no_stale_rows();
}

fn picture() -> Image {
    crate::test_image::png()
}
