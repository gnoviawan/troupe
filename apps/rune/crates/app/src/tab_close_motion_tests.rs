//! Closing a tab lands at once, whatever its kind and wherever it sits: the tab bar, the pane
//! bodies and the launcher's composer are in their final place on the first frame. The launcher's
//! composer flies down into the chat it starts and never back up.

use std::collections::BTreeMap;

use client::ws::Output;
use model::workspace::{Event, Position};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;
use troupe_protocol::ws::{WsEvent, WsEventType};

use crate::State;

/// The app showing `chats` as tabs, each started from the project's launcher with one finished
/// turn, then `more` tabs.
fn app(chats: &[&str], more: impl IntoIterator<Item = Event>) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    for chat in chats {
        s.install_new_chat(chat, "agent-1");
        s.session.composer.morphed.insert((*chat).into(), "p-a".into());
        s.session.workspace.step(Event::AddAgentChatTab((*chat).into(), None));
        for (kind, payload) in [
            (WsEventType::UserPrompt, json!({ "agentId": "agent-1", "sessionId": chat, "turnId": "t1", "content": [{ "type": "text", "text": "hi" }] })),
            (WsEventType::MessageChunk, json!({ "agentId": "agent-1", "sessionId": chat, "role": "agent", "content": { "type": "text", "text": "hello" } })),
            (WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": chat, "turnId": "t1", "stopReason": "end_turn" })),
        ] {
            s.apply(Output::Event(WsEvent { sid: Some((*chat).into()), seq: 0, kind, payload }));
        }
        s.flush_chat();
    }
    for event in more {
        s.session.workspace.step(event);
    }
    let mut slot = Some(s);
    let spec = AppSpec { poll: Some(crate::poll), ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, crate::view) };
    let mut rt = App::new(spec).init(move || slot.take().expect("one state")).headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(0.05);
    }
    rt
}

/// What moves, fades or leaves over the half second after a tab closed, by key. The shimmer and
/// the toast anchor have motion of their own, and a tab that lands under the pointer shows its
/// close button, as any hovered tab does.
fn motion(rt: &mut Runtime<State>) -> Vec<String> {
    let mut first: BTreeMap<String, ([f32; 4], f32)> = BTreeMap::new();
    let mut moving = Vec::new();
    for n in 0..30 {
        rt.frame(if n == 0 { 0.0 } else { 0.016 });
        for e in rt.elements() {
            let Some(key) = e.key.filter(|k| k != "toaster" && k != "shimmer-band") else { continue };
            let Some(now) = rt.presented(&key) else { continue };
            let was = *first.entry(key.clone()).or_insert(now);
            let shifted = (0..4).any(|i| (now.0[i] - was.0[i]).abs() > 0.5) || (now.1 - was.1).abs() > 0.01 && !key.starts_with("tab-close-");
            if (shifted || e.exiting) && !moving.iter().any(|m: &String| m.starts_with(&format!("{key}:"))) {
                moving.push(format!("{key}: frame {n}, exiting {}, {was:?} to {now:?}", e.exiting));
            }
        }
    }
    moving
}

fn closes_at_once(mut rt: Runtime<State>, tab: &str) {
    // Not `tap`, which draws two frames: the first one after the press counts.
    let (x, y) = rt.find(&format!("tab-close-{tab}")).expect("the tab's close button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    let moving = motion(&mut rt);
    assert!(rt.find(&format!("tab-{tab}")).is_none(), "{tab} closed");
    assert!(moving.is_empty(), "closing {tab} moves nothing: {moving:#?}");
}

#[test]
fn closing_the_last_chat_tab_shows_the_launcher_in_place() {
    closes_at_once(app(&["c1"], []), "chat-c1");
}

#[test]
fn closing_a_chat_tab_in_the_background_moves_nothing() {
    closes_at_once(app(&["c1", "c2", "c3"], []), "chat-c1");
}

#[test]
fn closing_the_open_chat_tab_moves_nothing() {
    closes_at_once(app(&["c1", "c2"], []), "chat-c2");
}

#[test]
fn closing_any_kind_of_tab_moves_nothing() {
    let tabs = || {
        [
            Event::AddEditorTab("/w/alpha/a.md".into(), None),
            Event::AddGitTab("/w/alpha".into(), None),
            Event::AddGitHistoryTab("/w/alpha".into(), None),
            Event::AddAutomationsTab("p-a".into(), None),
        ]
    };
    let ids: Vec<String> = model::workspace::leaves(app(&["c1"], tabs()).state.session.workspace.root()).iter().flat_map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned())).collect();
    assert_eq!(ids.len(), 5, "{ids:?}");
    for id in &ids {
        closes_at_once(app(&["c1"], tabs()), id);
    }
}

#[test]
fn closing_a_split_panes_only_tab_gives_its_room_away_at_once() {
    let mut rt = app(&["c1", "c2"], []);
    rt.update_if(|s, _| {
        let pane = s.session.workspace.tree().active_pane_id.clone();
        s.session.workspace.step(Event::MoveTabToNewSplit("chat-c2".into(), pane.clone(), pane, Position::Right));
        true
    });
    for _ in 0..30 {
        rt.frame(0.05);
    }
    closes_at_once(rt, "chat-c2");
}

#[test]
fn another_windows_tabs_do_not_hide_a_closed_tab() {
    let mut shell = app(&["c1", "c2"], []);
    let other = app(&[], []);
    assert!(!ui::workspace::tab_closed(&shell.state.session.workspace));
    assert!(!ui::workspace::tab_closed(&other.state.session.workspace), "the other window has no tabs");
    shell.state.session.workspace.close("chat-c2");
    assert!(ui::workspace::tab_closed(&shell.state.session.workspace), "the shell closed one");
    assert!(!ui::workspace::tab_closed(&other.state.session.workspace), "and only the shell did");
}
