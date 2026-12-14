use client::ws::Output;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use super::inputs_at;
use crate::State;
use crate::tests::{connected, present, projects_frame, read_reply, runtime_with, tap};

/// The seeded state with `n` chats in alpha, `chat-0` the newest.
fn seeded(n: usize) -> State {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!(rows(n)))) });
    s
}

fn rows(n: usize) -> Vec<Value> {
    (0..n)
        .map(|i| json!({ "sessionId": format!("chat-{i}"), "projectId": "p-a", "title": format!("Chat {i}"), "createdAt": 1000.0 - i as f64, "lastActivityAt": 1000.0 - i as f64 }))
        .collect()
}

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?.label
}

/// What debug builds found when they built a reused rail list again: anything here is an
/// input the stamp misses.
fn stale() -> Vec<String> {
    rune::memo::region_warnings().into_iter().filter(|w| w.contains("\"rail-lists\"")).collect()
}

fn commit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        f(s);
        true
    });
    rt.frame(0.1);
    rt.frame(0.2);
}

fn secondary(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

/// A system back press, as `poll` handles it.
fn back(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| s.close_top());
    rt.frame(0.016);
    rt.frame(0.032);
}

/// The chat menu's item labelled `label`.
fn menu_item(rt: &Runtime<State>, label: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item")))
        .find(|e| e.label.as_deref() == Some(label) || e.text.as_deref() == Some(label))
        .and_then(|e| e.key)
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn stamp(s: &State) -> u64 {
    inputs_at(s, s.tokens(), !s.layout.record.rail_expanded, false, 5_000_000.0)
}

#[test]
fn a_new_chat_list_and_a_chat_turning_busy_show_on_the_cached_rail() {
    let mut rt = runtime_with(seeded(2), (1280.0, 800.0));
    assert_eq!(label(&rt, "rail-chat-chat-1").as_deref(), Some("Chat 1"));
    commit(&mut rt, |s| {
        let mut listed = rows(2);
        listed.push(json!({ "sessionId": "chat-new", "projectId": "p-a", "title": "Fresh", "lastActivityAt": 2000.0 }));
        s.chats_listed(Ok(Some(json!(listed))));
    });
    assert_eq!(label(&rt, "rail-chat-chat-new").as_deref(), Some("Fresh"));
    commit(&mut rt, |s| {
        s.apply(Output::WatchDelta {
            watch: WsWatchName::ChatActivity,
            scope: String::new(),
            delta: json!({ "sessionId": "chat-1", "busy": true, "needsYou": false, "unread": false, "turnEnd": null, "projectId": "p-a" }),
        });
    });
    assert_eq!(label(&rt, "rail-chat-chat-1").as_deref(), Some("Chat 1, Running"));
    assert_eq!(stale(), Vec::<String>::new());
}

#[test]
fn a_menu_a_rename_and_a_theme_preview_show_on_the_cached_rail() {
    let mut rt = runtime_with(seeded(2), (1280.0, 800.0));
    secondary(&mut rt, "rail-chat-chat-1");
    assert_eq!(rt.state.rail.chat.as_deref(), Some("chat-1"));
    assert!(rt.state.overlays.is_open(crate::rail::CHAT_MENU));
    back(&mut rt);
    assert!(!rt.state.overlays.is_open(crate::rail::CHAT_MENU));
    secondary(&mut rt, "rail-chat-chat-1");
    let rename = menu_item(&rt, "Rename").expect("a project chat's menu offers Rename");
    tap(&mut rt, &rename);
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD));
    assert!(!present(&rt, "rail-chat-chat-1"), "the field takes the row's place");
    for c in "Nope".chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
        rt.frame(0.016);
    }
    key(&mut rt, Key::Escape);
    assert!(rt.state.rail.rename.is_none());
    assert_eq!(label(&rt, "rail-chat-chat-1").as_deref(), Some("Chat 1"), "the row is back");
    tap(&mut rt, "rail-color-themes");
    // The picker is already open, so this commit changes only the theme the rail paints in.
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.preview, Some("termul-light"));
    assert_eq!(stale(), Vec::<String>::new());
}

#[test]
fn the_collapsed_rail_follows_the_pointer_on_a_chat_icon() {
    let mut rt = runtime_with(seeded(2), (1280.0, 800.0));
    if rt.state.layout.record.rail_expanded {
        tap(&mut rt, "rail-toggle");
    }
    assert!(!rt.state.layout.record.rail_expanded);
    let (x, y) = rt.find("rail-chat-chat-1").expect("the collapsed rail's chat icon");
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(rt.state.rail.hovered_chat.as_deref(), Some("chat-1"));
    assert_eq!(stale(), Vec::<String>::new());
}

#[test]
fn the_clock_moves_the_stamp_only_when_an_age_label_would_change() {
    let mut s = seeded(1);
    s.chats_listed(Ok(Some(json!([{ "sessionId": "chat-0", "projectId": "p-a", "title": "Chat 0", "lastActivityAt": 0.0 }]))));
    let at = |now: f64| inputs_at(&s, s.tokens(), false, false, now);
    assert_eq!(at(10_000.0), at(50_000.0), "\"now\" for the whole first minute");
    assert_ne!(at(50_000.0), at(61_000.0), "\"1m\" once it has passed");
    assert_eq!(at(2.0 * 3_600_000.0 + 1_000.0), at(2.0 * 3_600_000.0 + 59.0 * 60_000.0), "\"2h\" for the whole hour");
    assert_eq!(crate::ids::age(61_000.0, 0.0), "1m");
    assert_eq!(crate::ids::age(10_000.0, 0.0), "now");
}

#[test]
fn typing_in_the_composer_and_a_toast_leave_the_rail_cached() {
    let mut rt = runtime_with(seeded(2), (1280.0, 800.0));
    let before = stamp(&rt.state);
    let host = crate::composer::Host::Launcher("p-a".to_owned());
    for typed in ["h", "he", "hello"] {
        let host = host.clone();
        commit(&mut rt, move |s| s.draft_mut(&host).edit = rune::TextEdit::new(typed));
    }
    commit(&mut rt, |s| {
        s.toasts.push(0.0, ui::overlay::ToastKind::Message, "Saved to Notes", None);
    });
    assert_eq!(rt.state.draft(&host).map(|d| d.edit.text.clone()).as_deref(), Some("hello"));
    assert_eq!(stamp(&rt.state), before, "nothing the rail lists read changed");
    assert_eq!(stale(), Vec::<String>::new());
}

/// The debug check compares elements without their handlers, so this asserts a handler
/// directly: a row's menu acts on the chat as the list now shows it, not as it was first built.
#[test]
fn a_cached_rows_menu_opens_on_the_chat_as_listed_now() {
    let mut rt = runtime_with(seeded(2), (1280.0, 800.0));
    commit(&mut rt, |s| {
        let mut listed = rows(2);
        listed[1]["title"] = json!("Renamed");
        s.chats_listed(Ok(Some(json!(listed))));
    });
    commit(&mut rt, |s| {
        s.toasts.push(0.0, ui::overlay::ToastKind::Message, "Saved to Notes", None);
    });
    secondary(&mut rt, "rail-chat-chat-1");
    assert_eq!(rt.state.rail.chat_row.as_ref().map(|c| c.title.as_str()), Some("Renamed"));
    assert_eq!(stale(), Vec::<String>::new());
}
