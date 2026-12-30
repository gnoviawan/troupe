use client::ws::Output;
use model::git::DiffStat;
use model::rail_peek::{OPEN_DELAY, Target};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::State;
use crate::tests::{connected, present, projects_frame, read_reply, runtime_with, tap};

/// The seeded state with `n` chats in alpha (`chat-0` the newest), `activity` as the
/// `chat_activity` watch state, and the rail collapsed.
fn collapsed(n: usize, activity: Value) -> Runtime<State> {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    let chats: Vec<_> = (0..n)
        .map(|i| json!({ "sessionId": format!("chat-{i}"), "projectId": "p-a", "title": format!("Chat {i}"), "lastActivityAt": 1000.0 - i as f64 }))
        .collect();
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!(chats))) });
    s.apply(Output::WatchState { watch: WsWatchName::ChatActivity, scope: String::new(), state: json!({ "sessions": activity }) });
    s.layout.record.rail_expanded = false;
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.05);
    rt
}

fn record(busy: bool, needs_you: bool, unread: bool) -> Value {
    json!({ "busy": busy, "needsYou": needs_you, "unread": unread, "turnEnd": null, "projectId": "p-a" })
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no {key}"))
        .label
        .unwrap_or_default()
}

/// Rests the pointer on `key` at app time `at`, then lets the hover intent run out.
pub(crate) fn rest_on(rt: &mut Runtime<State>, key: &str, at: f64) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.state.now = at;
    rt.pointer_move(x, y);
    rt.frame(0.1);
    tick(rt, at + OPEN_DELAY);
}

/// Moves the pointer off the rail and its panels.
fn leave(rt: &mut Runtime<State>) {
    rt.pointer_move(1000.0, 700.0);
    rt.frame(0.1);
}

pub(crate) fn tick(rt: &mut Runtime<State>, now: f64) {
    tick_focused(rt, now, None);
}

/// [`tick`] with keyboard focus on the element keyed `focused`.
fn tick_focused(rt: &mut Runtime<State>, now: f64, focused: Option<&str>) {
    rt.update_if(|s, _| {
        s.now = now;
        s.rail_peek_tick(now, focused).0
    });
    rt.frame(0.2);
}

#[test]
fn the_collapsed_rail_draws_an_icon_per_chat_with_its_status_dot_and_dots_for_show_more() {
    let mut rt = collapsed(
        7,
        json!({ "chat-0": record(true, false, false), "chat-1": record(false, true, false), "chat-2": record(false, false, true) }),
    );
    for i in 0..5 {
        assert!(present(&rt, &format!("rail-chat-chat-{i}")), "chat-{i}");
    }
    assert!(!present(&rt, "rail-chat-chat-5"));
    // No titles on the collapsed rail: the accessible name carries the title and the state.
    assert_eq!(label(&rt, "rail-chat-chat-1"), "Chat 1, Needs you");
    assert!(present(&rt, "rail-chat-status-running"));
    assert!(present(&rt, "rail-chat-status-needs-you"));
    assert!(present(&rt, "rail-chat-status-done"));
    assert_eq!(label(&rt, "rail-show-more-p-a"), "Show 2 more chats");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("···")));
    tap(&mut rt, "rail-show-more-p-a");
    assert!(present(&rt, "rail-chat-chat-6"));
    assert_eq!(label(&rt, "rail-show-more-p-a"), "Show fewer chats");
}

#[test]
fn a_folded_project_draws_no_chats_on_the_collapsed_rail() {
    let mut rt = collapsed(2, json!({}));
    rt.update_if(|s, _| {
        s.toggle_project_chats("p-a");
        true
    });
    rt.frame(0.2);
    assert!(!present(&rt, "rail-chat-chat-0"));
    assert!(!present(&rt, "rail-chats-p-a"));
}

#[test]
fn resting_on_the_chats_opens_the_peek_with_the_project_row_and_expanded_rows() {
    let mut rt = collapsed(7, json!({ "chat-1": record(false, true, false) }));
    let (x, y) = rt.find("rail-chat-chat-0").expect("the chat icon");
    rt.state.now = 10.0;
    rt.pointer_move(x, y);
    rt.frame(0.1);
    tick(&mut rt, 10.3);
    assert!(!present(&rt, "rail-chat-peek"), "not before the hover intent");
    tick(&mut rt, 10.0 + OPEN_DELAY);
    assert!(present(&rt, "rail-chat-peek"));
    assert_eq!(rt.state.rail.peek.shown(), Some(&Target::Chats("p-a".into())));
    assert!(present(&rt, "rail-panel-project"));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("alpha")));
    // The peek's rows are the expanded rows: titles, trails and Show more in words.
    assert_eq!(label(&rt, "rail-peek-chat-chat-1"), "Chat 1, Needs you");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Chat 0")));
    assert_eq!(label(&rt, "rail-peek-show-more-p-a"), "Show 2 more");
    tap(&mut rt, "rail-peek-chat-chat-2");
    assert_eq!(rt.state.rail.peek.shown(), None, "a chat opened from the peek closes it");
}

#[test]
fn opening_a_chat_from_its_collapsed_icon_closes_the_peek() {
    let mut rt = collapsed(3, json!({}));
    rest_on(&mut rt, "rail-chat-chat-0", 10.0);
    assert!(present(&rt, "rail-chat-peek"));
    tap(&mut rt, "rail-chat-chat-1");
    assert_eq!(rt.state.rail.peek.shown(), None);
}

#[test]
fn the_project_card_shows_the_uncommitted_diff_stat_and_a_crash() {
    let mut rt = collapsed(0, json!({}));
    rt.update_if(|s, _| {
        let key = model::workspace::normalize_path("/w/alpha");
        s.session.git.cache.diff_stats.insert(key, DiffStat { added: 13, removed: 3, files: None, root: None });
        true
    });
    rest_on(&mut rt, "project-item-p-a", 5.0);
    assert!(present(&rt, "rail-project-card"));
    assert_eq!(label(&rt, "project-diff-stat"), "Uncommitted changes: 13 added, 3 removed");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("+13 \u{2212}3")));
    assert!(!present(&rt, "rail-project-card-crashed"));
    // A clean tree shows no stat.
    rt.update_if(|s, _| {
        s.session.git.cache.diff_stats.clear();
        true
    });
    rt.frame(0.3);
    assert!(present(&rt, "rail-project-card"));
    assert!(!present(&rt, "project-diff-stat"));
}

#[test]
fn leaving_the_project_icon_closes_its_card_after_the_close_delay() {
    let mut rt = collapsed(0, json!({}));
    rest_on(&mut rt, "project-item-p-a", 5.0);
    assert!(present(&rt, "rail-project-card"));
    rt.state.now = 6.0;
    rt.pointer_move(900.0, 700.0);
    rt.frame(0.3);
    tick(&mut rt, 6.0 + model::rail_peek::CLOSE_DELAY);
    assert!(!present(&rt, "rail-project-card"));
}

#[test]
fn the_collapsed_rail_watches_each_projects_diff_stat_and_releases_them_when_expanded() {
    let mut rt = collapsed(0, json!({}));
    rt.state.session.status = client::link::Status::Live;
    tick(&mut rt, 1.0);
    let watched: Vec<&str> = rt.state.rail.stat_watches.iter().map(String::as_str).collect();
    assert_eq!(watched, ["/w/alpha", "/w/beta", "/w/gamma"]);
    rt.update_if(|s, _| {
        s.layout.record.rail_expanded = true;
        true
    });
    rt.frame(0.3);
    tick(&mut rt, 2.0);
    assert!(rt.state.rail.stat_watches.is_empty());
}

#[test]
fn the_expanded_rail_opens_no_hover_panel() {
    let mut rt = collapsed(2, json!({}));
    rt.update_if(|s, _| {
        s.layout.record.rail_expanded = true;
        true
    });
    rt.frame(0.3);
    rest_on(&mut rt, "project-item-p-a", 5.0);
    assert_eq!(rt.state.rail.peek.shown(), None);
    assert!(!present(&rt, "rail-project-card"));
}

#[test]
fn keyboard_focus_on_a_collapsed_chat_opens_the_peek_and_escape_closes_it() {
    let mut rt = collapsed(3, json!({}));
    tick_focused(&mut rt, 10.0, Some("rail-chat-chat-1"));
    tick_focused(&mut rt, 10.3, Some("rail-chat-chat-1"));
    assert!(!present(&rt, "rail-chat-peek"), "after the same intent delay as hover");
    tick_focused(&mut rt, 10.0 + OPEN_DELAY, Some("rail-chat-chat-1"));
    assert_eq!(rt.state.rail.peek.shown(), Some(&Target::Chats("p-a".into())));
    // Focus moving along the same list keeps it; Escape closes it at once.
    tick_focused(&mut rt, 11.0, Some("rail-chat-chat-2"));
    assert!(present(&rt, "rail-chat-peek"));
    // The app's key hook (`keys::on_key`), as the window routes an unhandled Escape.
    let escape = KeyEvent { key: Key::Escape, mods: Mods::default() };
    rt.update_if(|s, tx| crate::keys::on_key(s, &escape, tx));
    rt.frame(0.016);
    assert_eq!(rt.state.rail.peek.shown(), None);
    tick_focused(&mut rt, 12.0, Some("rail-chat-chat-2"));
    assert_eq!(rt.state.rail.peek.next(), None, "resting focus does not reopen it");
    tick_focused(&mut rt, 12.0 + OPEN_DELAY, Some("rail-chat-chat-2"));
    assert!(!present(&rt, "rail-chat-peek"));
    // Tab to a sibling chat icon of the same project: the peek opens again after the delay.
    tick_focused(&mut rt, 13.0, Some("rail-chat-chat-0"));
    tick_focused(&mut rt, 13.3, Some("rail-chat-chat-0"));
    assert!(!present(&rt, "rail-chat-peek"));
    tick_focused(&mut rt, 13.0 + OPEN_DELAY, Some("rail-chat-chat-0"));
    assert!(present(&rt, "rail-chat-peek"));
}

#[test]
fn focus_on_a_project_icon_opens_its_card_and_blur_closes_it() {
    let mut rt = collapsed(1, json!({}));
    tick_focused(&mut rt, 10.0, Some("project-item-p-b"));
    tick_focused(&mut rt, 10.0 + OPEN_DELAY, Some("project-item-p-b"));
    assert_eq!(rt.state.rail.peek.shown(), Some(&Target::Card("p-b".into())));
    tick_focused(&mut rt, 11.0, None);
    tick_focused(&mut rt, 11.2, None);
    assert_eq!(rt.state.rail.peek.shown(), None);
}

#[test]
fn the_peeks_show_more_is_its_own_and_resets_when_the_peek_closes() {
    let mut rt = collapsed(7, json!({}));
    rest_on(&mut rt, "rail-chat-chat-0", 10.0);
    tap(&mut rt, "rail-peek-show-more-p-a");
    assert!(present(&rt, "rail-peek-chat-chat-6"));
    assert_eq!(label(&rt, "rail-peek-show-more-p-a"), "Show less");
    // The collapsed rail's own list stays folded.
    assert!(!rt.state.rail.shown_all.contains("project:p-a"));
    assert!(!present(&rt, "rail-chat-chat-6"));
    rt.state.rail.peek.close();
    leave(&mut rt);
    rest_on(&mut rt, "rail-chat-chat-0", 20.0);
    assert_eq!(label(&rt, "rail-peek-show-more-p-a"), "Show 2 more");
    // And the collapsed rail's "···" leaves the peek folded.
    rt.state.rail.peek.close();
    leave(&mut rt);
    rt.state.rail.shown_all.insert("project:p-a".into());
    rt.frame(0.2);
    rest_on(&mut rt, "rail-chat-chat-0", 30.0);
    assert_eq!(label(&rt, "rail-peek-show-more-p-a"), "Show 2 more");
}

#[test]
fn another_projects_or_a_project_menu_does_not_hold_the_peek() {
    let mut rt = collapsed(3, json!({}));
    rest_on(&mut rt, "rail-chat-chat-0", 10.0);
    rt.state.now = 10.5;
    leave(&mut rt);
    // A project menu, or a chat menu for a chat outside the peeked project, holds nothing.
    rt.state.rail.project = Some("p-a".into());
    rt.state.overlays.open(crate::rail::PROJECT_MENU);
    rt.state.rail.chat = Some("elsewhere".into());
    rt.state.overlays.open(crate::rail::CHAT_MENU);
    tick(&mut rt, 11.0);
    assert_eq!(rt.state.rail.peek.shown(), None);
}

#[test]
fn a_chat_menu_on_one_of_the_peeked_projects_rows_holds_the_peek() {
    let mut rt = collapsed(3, json!({}));
    rest_on(&mut rt, "rail-chat-chat-0", 20.0);
    rt.state.now = 20.5;
    leave(&mut rt);
    rt.state.rail.chat = Some("chat-1".into());
    rt.state.overlays.open(crate::rail::CHAT_MENU);
    tick(&mut rt, 21.0);
    assert_eq!(rt.state.rail.peek.shown(), Some(&Target::Chats("p-a".into())));
    rt.state.overlays.close(crate::rail::CHAT_MENU);
    tick(&mut rt, 21.1);
    assert_eq!(rt.state.rail.peek.shown(), None);
}

#[test]
fn f2_on_a_collapsed_chat_icon_renames_it_in_the_peek_which_stays_up() {
    let mut rt = collapsed(3, json!({}));
    rt.update(|_, tx| tx.focus_when_shown("rail-chat-chat-1", false));
    rt.frame(0.016);
    rt.frame(0.032);
    rt.key(KeyEvent { key: Key::Function(2), mods: Mods::default() });
    rt.frame(0.05);
    assert_eq!(rt.state.rail.peek.shown(), Some(&Target::Chats("p-a".into())), "the peek opens at once");
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD), "the field is drawn in the peek");
    // Focus on the field (not a trigger) and the pointer away: the rename holds the peek.
    tick_focused(&mut rt, 10.0, Some(crate::rail_forms::RENAME_FIELD));
    tick_focused(&mut rt, 12.0, Some(crate::rail_forms::RENAME_FIELD));
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD));
}

#[test]
fn a_chat_past_show_more_stays_in_the_peek_while_it_is_renamed() {
    let mut rt = collapsed(7, json!({}));
    rt.update(|s, tx| s.start_chat_rename("chat-6", "Chat 6", tx));
    rt.frame(0.05);
    assert!(!rt.state.rail.peek.shown_all(), "the peek list stays folded");
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD), "but the renamed row is drawn");
}
