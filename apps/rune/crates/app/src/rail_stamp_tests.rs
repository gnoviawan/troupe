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

/// The stamp parts with the clock fixed, as `rail_view::body` reads them.
fn named(s: &State) -> [(&'static str, u64); super::PARTS] {
    super::parts(s, s.tokens(), !s.layout.record.rail_expanded, false, 5_000_000.0)
}

/// One frame of the app: its poll, then the view, as the window runs them.
fn step(rt: &mut Runtime<State>, t: &mut f64) {
    *t += 0.05;
    let now = *t;
    rt.update_if(move |s, tx| crate::poll(s, now, tx));
    rt.frame(now);
}

/// Runs `act` then a frame, `times` times, and names every stamp part that moved between two
/// frames, with how many times the lists' closure ran meanwhile.
fn watch(rt: &mut Runtime<State>, t: &mut f64, times: usize, mut act: impl FnMut(&mut Runtime<State>, usize)) -> (Vec<&'static str>, usize) {
    let builds = crate::rail_view::LIST_BUILDS.with(std::cell::Cell::get);
    let mut last = named(&rt.state);
    let mut moved = Vec::new();
    for i in 0..times {
        act(rt, i);
        step(rt, t);
        let now = named(&rt.state);
        for ((name, a), (_, b)) in last.iter().zip(now.iter()) {
            if a != b && !moved.contains(name) {
                moved.push(*name);
            }
        }
        last = now;
    }
    (moved, crate::rail_view::LIST_BUILDS.with(std::cell::Cell::get) - builds)
}

/// An open chat with a long transcript and a quiet host, its composer enabled, its lists keyed
/// by a plain memo so a build count is exact.
fn open_chat(t: &mut f64) -> Runtime<State> {
    crate::rail_view::PLAIN_MEMO.with(|plain| plain.set(true));
    let mut rt = crate::composer_accounts_tests::claude_chat();
    rt.update_if(|s, _| {
        if s.session.host.is_none() {
            s.session.host = Some(crate::host::Host::quiet());
        }
        let rows = s.session.chat.acp.messages.entry("chat-1".to_owned()).or_default();
        for i in 0..60 {
            let text = format!("Line {i} of an earlier reply, long enough to wrap across the transcript once or twice.");
            let message = json!({ "id": format!("m{i}"), "role": if i % 2 == 0 { "user" } else { "agent" }, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": f64::from(i) });
            rows.push(serde_json::from_value(message).expect("a message"));
        }
        true
    });
    for _ in 0..4 {
        step(&mut rt, t);
    }
    rt
}

#[test]
fn typing_into_an_open_chats_composer_builds_the_rail_lists_no_more() {
    let mut t = 10.0;
    let mut rt = open_chat(&mut t);
    tap(&mut rt, "composer-chat-chat-1-field");
    for _ in 0..3 {
        step(&mut rt, &mut t);
    }
    let text = "hello rail";
    let chars: Vec<char> = text.chars().collect();
    let (moved, builds) = watch(&mut rt, &mut t, chars.len(), |rt, i| {
        rt.key(KeyEvent { key: Key::Text(chars[i].to_string()), mods: Mods::default() });
    });
    let host = crate::composer::Host::Chat("chat-1".to_owned());
    let typed = rt.state.draft(&host).map(|d| d.edit.text.clone()).unwrap_or_default();
    assert!(typed.contains(text), "the keys reached the chat's composer: {typed:?}");
    assert_eq!((moved, builds), (Vec::<&str>::new(), 0), "stamp parts that moved, and lists built, while typing");
}

#[test]
fn scrolling_a_transcript_builds_the_rail_lists_no_more() {
    let mut t = 10.0;
    let mut rt = open_chat(&mut t);
    let scroll = "chat-scroll-chat-1";
    let (x, y) = rt.find(scroll).expect("the open chat's transcript");
    assert_eq!(rt.scroll_at_bottom(scroll), Some(true), "a chat opens at its end");
    let (moved, builds) = watch(&mut rt, &mut t, 6, |rt, _| {
        rt.wheel(x, y, 120.0);
    });
    assert_eq!(rt.scroll_at_bottom(scroll), Some(false), "the wheel moved the transcript");
    assert_eq!((moved, builds), (Vec::<&str>::new(), 0), "stamp parts that moved, and lists built, while scrolling");
}

#[test]
fn a_plain_memo_counts_a_lists_build_when_an_input_moves() {
    let mut t = 10.0;
    let mut rt = open_chat(&mut t);
    let (moved, builds) = watch(&mut rt, &mut t, 1, |rt, _| {
        rt.update_if(|s, _| {
            s.rail.shown_all.insert("project:p-a".to_owned());
            true
        });
    });
    assert_eq!((moved, builds), (vec!["rail"], 1), "one input moved, one build");
}
