//! The rail's View options (`rail-view-menu.test.tsx`, `rail-view.test.tsx` and
//! `ProjectSidebar.test.tsx` cover React).

use client::ws::{Command, Output};
use model::sidebar_layout::view_options::{ChatSort, ProjectSort, Show, View};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use super::{HOLD_RELEASE, VIEW_MENU, VIEW_TOGGLE, empty_words, view_label};
use crate::State;
use crate::tests::{chats_state_with, confirm_write, layout_write, present, runtime_with, shared_layout_runtime, tap, tap_settled};

/// alpha's `n` chats (`Chat 0` the newest), and `others` after them.
fn runtime(n: usize, others: Vec<Value>) -> Runtime<State> {
    shared_layout_runtime(chats_state_with(n, others))
}

fn activity(rt: &mut Runtime<State>, sessions: Value) {
    rt.update(|s, _| s.apply(Output::WatchState { watch: WsWatchName::ChatActivity, scope: String::new(), state: json!({ "sessions": sessions.clone() }) }));
    rt.frame(0.016);
}

fn set_view(rt: &mut Runtime<State>, view: View) {
    rt.update(|s, _| {
        s.set_rail_view(view.clone());
        confirm_write(s);
    });
    rt.frame(0.016);
}

/// Whether a live element's name starts with `words` (a menu row's badge follows its label).
fn named(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.label.as_deref().is_some_and(|l| l.starts_with(words)) && !e.exiting)
}

/// Runs frames until rows that moved have landed (rows slide to their new place).
fn settle(rt: &mut Runtime<State>) {
    for _ in 0..90 {
        rt.frame(0.016);
    }
}

/// The project rows in the order drawn, top to bottom.
fn project_order(rt: &mut Runtime<State>) -> Vec<String> {
    settle(rt);
    let mut rows: Vec<(f32, String)> = ["p-a", "p-b", "p-c"]
        .iter()
        .filter_map(|id| rt.find(&format!("project-item-{id}")).map(|(_, y)| (y, (*id).to_owned())))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, id)| id).collect()
}

/// alpha's chat rows in the order drawn.
fn chat_order(rt: &mut Runtime<State>, ids: &[&str]) -> Vec<String> {
    settle(rt);
    let mut rows: Vec<(f32, String)> =
        ids.iter().filter_map(|id| rt.find(&format!("rail-chat-{id}")).map(|(_, y)| (y, (*id).to_owned()))).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, id)| id).collect()
}

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?.label
}

#[test]
fn the_button_names_what_is_on() {
    let view = |project_sort, chat_sort, show| model::sidebar_layout::view_options::RailView { project_sort, chat_sort, show };
    assert_eq!(view_label(&view(ProjectSort::Manual, ChatSort::Activity, Show::All)), "View options");
    assert_eq!(view_label(&view(ProjectSort::Name, ChatSort::Activity, Show::All)), "View options (sorted)");
    assert_eq!(view_label(&view(ProjectSort::Manual, ChatSort::Activity, Show::Running)), "View options (filtered)");
    assert_eq!(empty_words(Show::NeedsYou), "No chats need you");
    assert_eq!(empty_words(Show::Running), "Nothing running");
    assert_eq!(empty_words(Show::Unread), "No unread chats");
}

#[test]
fn the_menu_saves_a_sort_in_the_shared_layout_and_reset_puts_the_defaults_back() {
    let mut rt = runtime(2, Vec::new());
    assert_eq!(label(&rt, VIEW_TOGGLE).as_deref(), Some("View options"));
    tap(&mut rt, VIEW_TOGGLE);
    assert!(rt.state.overlays.is_open(VIEW_MENU));
    for words in ["Sort projects", "Sort chats", "Show only", "Collapse all", "Expand all", "Focus mode", "Mark all as read", "Reset to defaults"] {
        assert!(named(&rt, words), "{words}");
    }
    rt.update(|s, _| s.overlays.open(super::PROJECT_SORT_MENU));
    rt.frame(0.016);
    let name = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Name") && !e.exiting).and_then(|e| e.key).expect("Name");
    tap(&mut rt, &name);
    let (_, value) = layout_write(&rt.state).expect("the sort is written");
    assert_eq!(value["data"]["view"], json!({ "projectSort": "name" }));
    assert!(!rt.state.overlays.is_open(VIEW_MENU), "a pick closes the menu");
    rt.update(|s, _| confirm_write(s));
    rt.frame(0.016);
    assert_eq!(label(&rt, VIEW_TOGGLE).as_deref(), Some("View options (sorted)"));
    rt.update(|s, _| s.reset_rail_view());
    let (_, value) = layout_write(&rt.state).expect("the reset is written");
    assert!(value["data"].get("view").is_none());
}

#[test]
fn projects_sort_by_recent_activity_and_by_name() {
    let gamma = json!({ "sessionId": "g-1", "projectId": "p-c", "title": "G", "lastActivityAt": 5000.0 });
    let mut rt = runtime(2, vec![gamma]);
    assert_eq!(project_order(&mut rt), ["p-a", "p-b", "p-c"]);
    set_view(&mut rt, View { project_sort: Some(ProjectSort::Activity), ..View::default() });
    assert_eq!(project_order(&mut rt), ["p-c", "p-a", "p-b"]);
    set_view(&mut rt, View { project_sort: Some(ProjectSort::Name), ..View::default() });
    assert_eq!(project_order(&mut rt), ["p-a", "p-b", "p-c"]);
}

#[test]
fn a_refused_project_drag_hints_to_switch_to_manual_then_goes() {
    let mut rt = runtime(1, Vec::new());
    set_view(&mut rt, View { project_sort: Some(ProjectSort::Name), ..View::default() });
    rt.update(|s, _| s.refuse_reorder("p-b"));
    rt.frame(0.016);
    assert!(present(&rt, "rail-reorder-hint"));
    let now = rt.state.now;
    rt.update(|s, _| {
        s.rail_hold_tick(now + 2.0);
    });
    rt.frame(0.016);
    assert!(!present(&rt, "rail-reorder-hint"));
}

#[test]
fn chats_sort_by_name_with_pinned_kept_on_top_and_manual_moves_locked() {
    let titled = |id: &str, title: &str, at: f64| json!({ "sessionId": id, "projectId": "p-a", "title": title, "lastActivityAt": at, "createdAt": at });
    let mut rt = runtime(0, vec![titled("z", "zed", 900.0), titled("t", "Chat 10", 800.0), titled("n", "chat 9", 700.0)]);
    assert_eq!(chat_order(&mut rt, &["z", "t", "n"]), ["z", "t", "n"]);
    rt.update(|s, _| {
        s.pin_chat("p-a", "z", true);
        confirm_write(s);
    });
    set_view(&mut rt, View { chat_sort: Some(ChatSort::Name), ..View::default() });
    assert_eq!(chat_order(&mut rt, &["z", "t", "n"]), ["z", "n", "t"]);
    let arrange = rt.state.chat_arrange("p-a", "t").expect("arrange");
    assert!(arrange.sort_locked && !arrange.can_move_up && !arrange.can_move_down);
    assert!(!rt.state.chat_arrange("p-a", "z").expect("pinned").sort_locked, "Pinned keeps its manual order");
    let before = layout_write(&rt.state).map(|(call, _)| call);
    rt.update(|s, _| s.move_chat("p-a", "n", 1));
    assert_eq!(layout_write(&rt.state).map(|(call, _)| call), before, "a locked move writes nothing");
    set_view(&mut rt, View { chat_sort: Some(ChatSort::Created), ..View::default() });
    assert_eq!(chat_order(&mut rt, &["z", "t", "n"]), ["z", "t", "n"]);
}

#[test]
fn show_only_lists_the_matching_chats_and_says_when_none_match() {
    let mut rt = runtime(3, Vec::new());
    activity(&mut rt, json!({ "chat-1": { "busy": false, "needsYou": true, "unread": false, "turnEnd": null, "projectId": "p-a" } }));
    set_view(&mut rt, View { show: Some(Show::NeedsYou), ..View::default() });
    assert_eq!(label(&rt, VIEW_TOGGLE).as_deref(), Some("View options (filtered)"));
    assert!(present(&rt, "project-item-p-a"));
    assert!(!present(&rt, "project-item-p-b"), "a project with no matching chat goes");
    assert!(present(&rt, "rail-chat-chat-1"));
    assert!(!present(&rt, "rail-chat-chat-0"));
    set_view(&mut rt, View { show: Some(Show::Running), ..View::default() });
    assert!(present(&rt, "rail-view-empty"));
    assert!(!present(&rt, "project-item-p-a"));
    tap(&mut rt, "rail-view-show-all");
    let (_, value) = layout_write(&rt.state).expect("Show all is written");
    assert!(value["data"].get("view").is_none());
}

/// Show only filters the Quick chats too; with no match there the section keeps its header and
/// shows nothing extra. "Nothing matches" shows only when nothing does anywhere, under the
/// Projects header.
#[test]
fn show_only_filters_quick_chats_and_says_nothing_matches_under_the_projects_header() {
    let quick = |id: &str| json!({ "sessionId": id, "projectId": "__unassigned__", "kind": "quick", "title": id, "lastActivityAt": 10.0 });
    let mut rt = runtime(2, vec![quick("q-wait"), quick("q-read")]);
    let waits = json!({ "busy": false, "needsYou": true, "unread": false, "turnEnd": null, "projectId": null });
    activity(&mut rt, json!({ "q-wait": waits }));
    assert!(present(&rt, "rail-chat-q-wait") && present(&rt, "rail-chat-q-read"));
    set_view(&mut rt, View { show: Some(Show::NeedsYou), ..View::default() });
    assert!(present(&rt, "rail-chat-q-wait"), "the quick chat that needs you stays");
    assert!(!present(&rt, "rail-chat-q-read"), "a read quick chat goes");
    assert!(!present(&rt, "project-item-p-a"), "no project chat needs you");
    assert!(!present(&rt, "rail-view-empty"), "a quick chat matches, so something does");
    set_view(&mut rt, View { show: Some(Show::Running), ..View::default() });
    assert!(!present(&rt, "rail-chat-q-wait") && !present(&rt, "rail-chat-q-read"));
    assert!(present(&rt, "rail-section-toggle-quick-chats"), "the Quick chats header stays");
    assert!(present(&rt, "rail-view-empty"));
    let (_, header_y) = rt.find("rail-section-toggle-projects").expect("the Projects header");
    let (_, empty_y) = rt.find("rail-view-empty").expect("the empty state");
    assert!(empty_y > header_y, "the empty state sits under the Projects header ({empty_y} > {header_y})");
    // Show all hugs its label (a ghost button), as React's does.
    let [_, _, width, _] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-view-show-all") && !e.exiting).expect("Show all").rect;
    assert!(width < 100.0, "Show all is not stretched across the rail ({width})");
}

#[test]
fn show_only_and_the_text_filter_both_must_keep_a_chat() {
    let mut rt = runtime(3, Vec::new());
    let busy = json!({ "busy": true, "needsYou": false, "unread": false, "turnEnd": null, "projectId": "p-a" });
    activity(&mut rt, json!({ "chat-0": busy.clone(), "chat-2": busy }));
    set_view(&mut rt, View { show: Some(Show::Running), ..View::default() });
    tap(&mut rt, crate::rail_filter::FILTER_TOGGLE);
    rt.update(|s, _| s.rail.filter.as_mut().expect("the field").text = "chat 2".to_owned());
    rt.frame(0.016);
    assert!(present(&rt, "rail-chat-chat-2"));
    assert!(!present(&rt, "rail-chat-chat-0"));
}

#[test]
fn the_order_holds_under_the_pointer_and_lets_go_a_second_after_it_leaves() {
    let gamma = json!({ "sessionId": "g-1", "projectId": "p-c", "title": "G", "lastActivityAt": 5000.0 });
    let mut rt = runtime(2, vec![gamma]);
    set_view(&mut rt, View { project_sort: Some(ProjectSort::Activity), ..View::default() });
    assert_eq!(project_order(&mut rt), ["p-c", "p-a", "p-b"]);
    rt.update(|s, _| s.rail_hold_hover(true));
    rt.frame(0.016);
    // beta gets the newest activity while the pointer is on the rail.
    let mut chats = rt.state.session.chats.list().to_vec();
    let beta = json!({ "sessionId": "b-1", "projectId": "p-b", "title": "B", "lastActivityAt": 9000.0 });
    chats.push(serde_json::from_value(beta).expect("chat"));
    rt.update(|s, _| s.session.chats.replace(chats.clone()));
    rt.frame(0.016);
    assert_eq!(project_order(&mut rt), ["p-c", "p-a", "p-b"], "nothing moves under the pointer");
    rt.update(|s, _| s.rail_hold_hover(false));
    rt.frame(0.016);
    assert_eq!(project_order(&mut rt), ["p-c", "p-a", "p-b"], "held for a second after it leaves");
    let now = rt.state.now;
    rt.update(|s, _| {
        s.rail_hold_tick(now + HOLD_RELEASE);
    });
    rt.frame(0.016);
    assert_eq!(project_order(&mut rt), ["p-b", "p-c", "p-a"]);
}

/// A new turn in an existing chat: the host publishes a `chat_history` delta (its index
/// entry's activity moved), the rail rereads the index, and Recent activity re-sorts both
/// the projects and that project's chats once the hold lets go.
#[test]
fn a_new_turn_in_an_existing_chat_re_sorts_by_recent_activity_after_the_hold() {
    let gamma = json!({ "sessionId": "g-1", "projectId": "p-c", "title": "G", "lastActivityAt": 5000.0 });
    let mut rt = runtime(2, vec![gamma.clone()]);
    set_view(&mut rt, View { project_sort: Some(ProjectSort::Activity), ..View::default() });
    assert_eq!(project_order(&mut rt), ["p-c", "p-a", "p-b"]);
    assert_eq!(chat_order(&mut rt, &["chat-0", "chat-1"]), ["chat-0", "chat-1"]);
    rt.update(|s, _| s.rail_hold_hover(true));
    rt.frame(0.016);
    // chat-1 (alpha's older chat) gets a new turn.
    rt.update(|s, _| s.apply(Output::WatchDelta { watch: WsWatchName::ChatHistory, scope: String::new(), delta: json!({ "changed": ["chat-1"] }) }));
    let call = rt
        .state
        .session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::ListPersistedSessions, .. } => Some(*call),
            _ => None,
        })
        .expect("the delta rereads the index");
    let index = json!([
        { "sessionId": "chat-0", "projectId": "p-a", "title": "Chat 0", "lastActivityAt": 1000.0 },
        { "sessionId": "chat-1", "projectId": "p-a", "title": "Chat 1", "lastActivityAt": 9000.0 },
        gamma,
    ]);
    rt.update(|s, _| s.apply(Output::Reply { call, result: Ok(Some(index.clone())) }));
    rt.frame(0.016);
    assert_eq!(project_order(&mut rt), ["p-c", "p-a", "p-b"], "nothing moves under the pointer");
    rt.update(|s, _| s.rail_hold_hover(false));
    let now = rt.state.now;
    rt.update(|s, _| {
        s.rail_hold_tick(now + HOLD_RELEASE);
    });
    rt.frame(0.016);
    assert_eq!(project_order(&mut rt), ["p-a", "p-c", "p-b"], "alpha's new turn leads");
    assert_eq!(chat_order(&mut rt, &["chat-0", "chat-1"]), ["chat-1", "chat-0"], "and its chat leads alpha");
}

#[test]
fn mark_all_as_read_marks_every_unread_chat() {
    let mut rt = runtime(2, Vec::new());
    let unread = json!({ "busy": false, "needsYou": false, "unread": true, "turnEnd": { "seq": 4, "logEpoch": "e" }, "projectId": "p-a" });
    activity(&mut rt, json!({ "chat-0": unread }));
    assert!(rt.state.any_unread_chat());
    let mut marked = 0;
    rt.update(|s, _| marked = s.mark_all_chats_read());
    assert_eq!(marked, 1);
    let marks: Vec<Value> = rt
        .state
        .session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::MarkChatRead, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect();
    assert!(marks.contains(&json!({ "sessionId": "chat-0", "seq": 4, "logEpoch": "e" })), "{marks:?}");
}

#[test]
fn without_the_shared_layout_there_is_no_view_menu() {
    let rt = runtime_with(chats_state_with(2, Vec::new()), (1280.0, 800.0));
    assert!(!present(&rt, VIEW_TOGGLE));
}

#[test]
fn the_submenus_open_one_at_a_time_as_the_pointer_moves_down_the_menu() {
    use super::{CHAT_SORT_MENU, PROJECT_SORT_MENU, SHOW_MENU};
    let mut rt = runtime(2, Vec::new());
    tap(&mut rt, VIEW_TOGGLE);
    let open_subs = |rt: &Runtime<State>| -> Vec<&str> {
        [PROJECT_SORT_MENU, CHAT_SORT_MENU, SHOW_MENU].into_iter().filter(|k| rt.state.overlays.is_open(k)).collect()
    };
    // Sort projects, Sort chats, Show only: rows 0, 1 and 2 of the View options menu.
    for (row, want) in [(0, PROJECT_SORT_MENU), (1, CHAT_SORT_MENU), (2, SHOW_MENU)] {
        let (x, y) = rt.find(&format!("{VIEW_MENU}-item{row}")).expect("a submenu row");
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.12);
        rt.frame(0.0);
        assert_eq!(open_subs(&rt), [want], "resting on row {row} leaves only its submenu open");
    }
    assert!(rt.state.overlays.is_open(VIEW_MENU), "the View options menu stays open");
}

#[test]
fn a_long_value_widens_the_menu_instead_of_cutting_the_row_label() {
    // The width a row's label is drawn at, and the menu's.
    let widths = |rt: &Runtime<State>, row: usize| -> (f32, f32) {
        let item = format!("{VIEW_MENU}-item{row}");
        let label = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("label") && e.path.contains(&item) && !e.exiting)
            .unwrap_or_else(|| panic!("the label of {item}"));
        let menu = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-view-menu-menu") && !e.exiting).expect("the menu");
        (label.rect[2], menu.rect[2])
    };
    let measure = |view: View| {
        let mut rt = runtime(2, Vec::new());
        set_view(&mut rt, view);
        tap_settled(&mut rt, VIEW_TOGGLE);
        (widths(&rt, 0), widths(&rt, 1))
    };
    // Short values: Name and Name.
    let ((projects, narrow), (chats, _)) = measure(View { project_sort: Some(ProjectSort::Name), chat_sort: Some(ChatSort::Name), ..View::default() });
    assert!((narrow - 208.0).abs() < 0.5, "at least 208, as React's min-w-52: {narrow}");
    // Recent activity on both rows: the labels keep their whole width, the menu grows.
    let ((projects_long, wide), (chats_long, _)) = measure(View { project_sort: Some(ProjectSort::Activity), ..View::default() });
    assert_eq!(projects_long, projects, "Sort projects is not cut by \"Recent activity\"");
    assert_eq!(chats_long, chats, "Sort chats is not cut by \"Recent activity\"");
    assert!(wide > narrow, "the menu grows to its widest row: {wide} vs {narrow}");
}
