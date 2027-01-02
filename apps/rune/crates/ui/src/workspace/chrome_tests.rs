use model::Ids;
use model::persistence::{Hydrated, hydrate};
use rune::{Cx, El, Env, Runtime, text};
use serde_json::{Value, json};

use super::*;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

struct S {
    ws: Workspace,
    chat: ChatTab,
    slot: crate::editor::EditorSlot,
}

fn lens(s: &mut S) -> &mut Workspace {
    &mut s.ws
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let empty = || text("empty");
    let chat = s.chat;
    let slot = s.slot;
    let busy = matches!(slot, crate::editor::EditorSlot::Saving | crate::editor::EditorSlot::Reloading);
    let body = super::view(
        &s.ws,
        lens,
        t,
        cx,
        Slots {
            leading: Vec::new(),
            empty: &empty,
            launcher: &|| text("launcher"),
            new_tab: NewTab::default(),
            tab: &|_| None,
            title: &|tab| matches!(tab, Tab::AgentChat { .. }).then(|| "My Chat".to_owned()),
            badge: &|_| 0,
            glyph: &|_| None,
            chat_tab: &move |_| chat,
            browser_tab: &|_| super::BrowserTab::default(),
            editor_busy: &move |_| busy,
            editor_slot: &move |_| slot,
            terminal_closing: &|_| false,
            reload_blocked: &|_| None,
            can_fork: &|_| false,
            pop_out: false,
            dark: true,
            caption: 0.0,
        },
        &mut layer,
    );
    crate::overlay::root(body, layer)
}

fn hydrated_project(ws: &mut Workspace) -> Hydrated {
    let record = json!({
        "_version": 1,
        "data": {
            "openFiles": [],
            "activeFilePath": Value::Null,
            "expandedDirs": [],
            "activeTabId": "chat-s1",
            "paneLayout": {
                "type": "leaf",
                "id": "left",
                "tabs": [{ "type": "agent-chat", "id": "chat-s1", "sessionId": "s1" }],
                "activeTabId": "chat-s1"
            },
            "activePaneId": "left"
        }
    });
    hydrate(
        Some(record),
        Some("/p"),
        &[],
        None,
        ws.ids(),
        &mut Vec::new(),
    )
}

fn fixture(chat: ChatTab) -> Runtime<S> {
    let mut ws = Workspace::new(Box::new(Counter(0)));
    let hydrated = hydrated_project(&mut ws);
    ws.activate("p", Some(hydrated));
    let mut rt = Runtime::new(S { ws, chat, slot: crate::editor::EditorSlot::Idle }, view, (1000.0, 700.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.016);
    }
    rt
}

#[test]
fn an_editor_tab_close_slot_says_saving_and_draws_the_spinner() {
    let mut ws = Workspace::new(Box::new(Counter(0)));
    let record = json!({
        "_version": 1,
        "data": {
            "openFiles": [{
                "filePath": "/p/notes.md",
                "cursorPosition": { "line": 1, "col": 1 },
                "scrollTop": 0,
                "viewMode": "code",
                "isDirty": false,
                "lastModified": 1
            }],
            "activeFilePath": "/p/notes.md",
            "expandedDirs": [],
            "activeTabId": "edit-/p/notes.md",
            "paneLayout": {
                "type": "leaf",
                "id": "left",
                "tabs": [{ "type": "editor", "id": "edit-/p/notes.md", "filePath": "/p/notes.md" }],
                "activeTabId": "edit-/p/notes.md"
            },
            "activePaneId": "left"
        }
    });
    let hydrated = hydrate(Some(record), Some("/p"), &[], None, ws.ids(), &mut Vec::new());
    ws.activate("p", Some(hydrated));
    let mut rt = Runtime::new(
        S { ws, chat: ChatTab::default(), slot: crate::editor::EditorSlot::Saving },
        view,
        (1000.0, 700.0),
        Env::new(true, 1.0),
    );
    for _ in 0..3 {
        rt.frame(0.016);
    }
    let close = element(&rt, "tab-close-edit-/p/notes.md").expect("the close slot");
    assert_eq!(close.label.as_deref(), Some("Saving file"));
    assert!(!close.focusable, "a save in flight does not take the close");
    assert!(element(&rt, "tab-busy-edit-/p/notes.md").is_some(), "the slot draws the spinner");
    rt.update_if(|s, _| {
        s.slot = crate::editor::EditorSlot::Saved;
        true
    });
    rt.frame(0.016);
    let close = element(&rt, "tab-close-edit-/p/notes.md").expect("the close slot");
    assert_eq!(close.label.as_deref(), Some("Close notes.md"));
    assert!(element(&rt, "tab-saved-edit-/p/notes.md").is_some(), "saved draws the check");
}

fn element(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn a_working_chat_tab_spins_draws_the_live_edge_and_speaks_its_status() {
    let rt = fixture(ChatTab {
        status: ChatTabStatus::Working,
        busy: true,
        closed: false,
    });
    let status = element(&rt, "tab-status-chat-s1").expect("the status slot");
    assert_eq!(status.label.as_deref(), Some("Working"));
    assert!(element(&rt, "tab-spinner-chat-s1").is_some(), "the Working slot draws the spinner");
    assert!(element(&rt, "tab-live-chat-s1").is_some(), "the live edge");
    let tab = element(&rt, "tab-chat-s1").expect("the tab");
    assert_eq!(tab.label.as_deref(), Some("My Chat, Working"));
}

#[test]
fn needs_you_and_new_activity_use_their_own_dots_and_spoken_names() {
    let mut rt = fixture(ChatTab {
        status: ChatTabStatus::NeedsYou,
        busy: false,
        closed: false,
    });
    assert_eq!(
        element(&rt, "tab-status-chat-s1")
            .and_then(|e| e.label)
            .as_deref(),
        Some("Needs you")
    );
    assert_eq!(
        element(&rt, "tab-chat-s1").and_then(|e| e.label).as_deref(),
        Some("My Chat, Needs you")
    );
    assert!(element(&rt, "tab-live-chat-s1").is_none());
    assert!(element(&rt, "tab-spinner-chat-s1").is_none(), "Needs you replaces the spinner");
    let live_region = element(&rt, "tab-status-live-chat-s1").expect("the persistent live region");
    assert_eq!(live_region.role, "status");
    assert_eq!(live_region.label.as_deref(), Some("Needs you"));

    rt.update_if(|s, _| {
        s.chat.status = ChatTabStatus::NewActivity;
        true
    });
    rt.frame(0.016);
    assert_eq!(
        element(&rt, "tab-status-chat-s1")
            .and_then(|e| e.label)
            .as_deref(),
        Some("New activity")
    );
    assert_eq!(
        element(&rt, "tab-chat-s1").and_then(|e| e.label).as_deref(),
        Some("My Chat, New activity")
    );
    assert_eq!(
        element(&rt, "tab-status-live-chat-s1").and_then(|e| e.label).as_deref(),
        Some("New activity")
    );
}

#[test]
fn a_closed_chat_tab_dims_only_its_label() {
    let rt = fixture(ChatTab {
        status: ChatTabStatus::Idle,
        busy: false,
        closed: true,
    });
    let label = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("My Chat"))
        .expect("the tab label text");
    assert!(
        label.opacity < 0.61,
        "the label is muted, not struck through: {}",
        label.opacity
    );
    let tab = element(&rt, "tab-chat-s1").expect("the tab");
    assert_eq!(tab.label.as_deref(), Some("My Chat"));
}

#[test]
fn a_busy_chat_that_needs_you_keeps_the_live_edge_under_the_needs_you_dot() {
    // `alive={showWorking}` follows `turnBusy`, not the slot's priority.
    let rt = fixture(ChatTab {
        status: ChatTabStatus::NeedsYou,
        busy: true,
        closed: false,
    });
    assert!(element(&rt, "tab-live-chat-s1").is_some(), "the live edge is drawn while the turn runs");
    assert_eq!(
        element(&rt, "tab-status-chat-s1").and_then(|e| e.label).as_deref(),
        Some("Needs you")
    );
    assert!(element(&rt, "tab-spinner-chat-s1").is_none(), "the slot shows Needs you, not the spinner");
    assert_eq!(
        element(&rt, "tab-chat-s1").and_then(|e| e.label).as_deref(),
        Some("My Chat, Needs you")
    );
}

fn a11y_find<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node.get("key").and_then(Value::as_str) == Some(key) {
        return Some(node);
    }
    node.get("children")?.as_array()?.iter().find_map(|child| a11y_find(child, key))
}

#[test]
fn the_status_live_region_reaches_the_accessibility_tree_outside_the_tab() {
    // A `tab` is one leaf control that already says its status, so a live region inside it,
    // or one at zero opacity, would be pruned and never announce a background turn.
    let rt = fixture(ChatTab {
        status: ChatTabStatus::NeedsYou,
        busy: true,
        closed: false,
    });
    let tree: serde_json::Value = serde_json::from_str(&rt.accessibility_json().to_string()).expect("the tree is JSON");
    let live = a11y_find(&tree, "tab-status-live-chat-s1").expect("the live region is in the accessibility tree");
    assert_eq!(live.get("role").and_then(Value::as_str), Some("status"));
    assert_eq!(live.get("name").and_then(Value::as_str), Some("Needs you"));
    let tab = a11y_find(&tree, "tab-chat-s1").expect("the tab");
    assert!(a11y_find(tab, "tab-status-live-chat-s1").is_none(), "it is not inside the tab");
}

fn set_busy(rt: &mut Runtime<S>, busy: bool) {
    // Server data, not input: the commit that starts a turn plays no entrance transition.
    rt.update_if(|s, _| {
        s.chat.busy = busy;
        s.chat.status = if busy { ChatTabStatus::Working } else { ChatTabStatus::Idle };
        true
    });
}

fn idle() -> ChatTab {
    ChatTab {
        status: ChatTabStatus::Idle,
        busy: false,
        closed: false,
    }
}

#[test]
fn the_live_edge_fades_in_once_over_150ms_when_a_turn_starts() {
    // `animate-alive-in`: opacity 0 -> 1, 150 ms, cubic-bezier(0.23, 1, 0.32, 1), no loop.
    let mut rt = fixture(idle());
    assert!(element(&rt, "tab-live-chat-s1").is_none());
    set_busy(&mut rt, true);
    rt.frame(0.016);
    let start = element(&rt, "tab-live-chat-s1").expect("the live edge mounts with the turn");
    let phase = start.loop_phase.expect("the edge carries the alive-in sequence");
    assert!(phase < 0.5, "the fade has just begun: phase {phase}");
    assert!(start.opacity < 0.95, "the edge starts faded out: {}", start.opacity);
    rt.frame(0.03);
    let mid = element(&rt, "tab-live-chat-s1").and_then(|e| e.loop_phase).expect("still playing");
    assert!(mid > phase && mid < 1.0, "the fade advances: {phase} -> {mid}");
    for _ in 0..10 {
        rt.frame(0.016);
    }
    let end = element(&rt, "tab-live-chat-s1").expect("the edge stays while the turn runs");
    assert_eq!(end.loop_phase, Some(1.0), "the fade lands at 150 ms and holds; it does not loop");
    assert!(end.opacity > 0.99, "the edge rests fully opaque: {}", end.opacity);

    set_busy(&mut rt, false);
    rt.frame(0.016);
    assert!(
        rt.elements().iter().all(|e| e.key.as_deref() != Some("tab-live-chat-s1")),
        "the edge unmounts with the turn, with no exit fade"
    );
    set_busy(&mut rt, true);
    rt.frame(0.016);
    let again = element(&rt, "tab-live-chat-s1").and_then(|e| e.loop_phase).expect("a new turn");
    assert!(again < 0.5, "the next turn's edge fades in again: phase {again}");
}

#[test]
fn reduced_motion_shows_the_live_edge_whole_with_no_fade() {
    // `motion-reduce:animate-none`.
    let mut rt = fixture(idle());
    rt.set_system_reduced_motion(true);
    rt.frame(0.016);
    set_busy(&mut rt, true);
    rt.frame(0.016);
    let edge = element(&rt, "tab-live-chat-s1").expect("the live edge");
    assert_eq!(edge.loop_phase, None, "no alive-in sequence under reduced motion");
    assert!(edge.opacity > 0.99, "the edge shows whole at once: {}", edge.opacity);
}
