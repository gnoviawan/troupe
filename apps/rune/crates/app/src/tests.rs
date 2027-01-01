use client::link::Status;
use client::ws::{Command, Output};
use rune::{Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use crate::sync::Shared;
use crate::{State, view};

pub(crate) fn projects_frame() -> Output {
    let project = |id: &str, name: &str, color: &str| json!({ "id": id, "name": name, "color": color, "path": format!("/w/{name}"), "isArchived": false, "isDefault": id == "p-a" });
    Output::WatchState {
        watch: WsWatchName::Projects,
        scope: String::new(),
        state: json!({
            "projects": [project("p-a", "alpha", "blue"), project("p-b", "beta", "green"), project("p-c", "gamma", "purple")],
            "defaultProjectId": "p-a"
        }),
    }
}

pub(crate) fn read_reply(call: u64, value: Value) -> Output {
    let revision = if value.is_null() { 0 } else { 3 };
    Output::Reply {
        call,
        result: Ok(Some(
            json!({ "value": value, "revision": revision, "clientInstanceId": null }),
        )),
    }
}

/// A state that asked for its projects, its layout (call 1), active project (call 2) and
/// project prefs (call 3), `settings/app` (4), the shortcuts (5), the chats (6) and the MCP
/// registry (7).
pub(crate) fn connected() -> State {
    let mut s = State::default();
    s.begin();
    s.apply(Output::Status(Status::Live));
    s
}

/// A default state past its boot: `settings/app` and the shortcuts count as read (at the
/// revision `read_reply` answers), so an edit to either is written at once. Tests that need
/// an unread key start from `connected()` instead (`sync_unread_tests`).
pub(crate) fn booted() -> State {
    let mut s = State::default();
    s.mark_shared_read(Shared::AppSettings, 3);
    s.mark_shared_read(Shared::Shortcuts, 3);
    s
}

fn names(s: &State) -> Vec<&str> {
    s.session.projects
        .store
        .projects
        .iter()
        .map(|p| p.name.as_str())
        .collect()
}

/// The seeded state with `n` chats in alpha (as `with_chats`), before its runtime.
/// `chats_state` in a runtime: alpha has `n` chats.
pub(crate) fn with_chats_runtime(n: usize) -> Runtime<State> {
    runtime_with(chats_state(n), (1280.0, 800.0))
}

pub(crate) fn chats_state(n: usize) -> State {
    chats_state_with(n, Vec::new())
}

/// `chats_state` with `others` (chat records) listed after alpha's chats.
pub(crate) fn chats_state_with(n: usize, others: Vec<serde_json::Value>) -> State {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, serde_json::Value::Null));
    }
    s.apply(projects_frame());
    let mut chats: Vec<_> = (0..n)
        .map(|i| json!({ "sessionId": format!("chat-{i}"), "projectId": "p-a", "title": format!("Chat {i}"), "lastActivityAt": 1000.0 - i as f64 }))
        .collect();
    chats.extend(others);
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!(chats))) });
    s
}

/// `chats_state` in a runtime once the shared sidebar layout's first watch frame has landed: no record yet,
/// so this device imports its order, and the host confirms the import.
pub(crate) fn with_shared_layout(n: usize) -> Runtime<State> {
    runtime_with(shared_layout_state(n), (1280.0, 800.0))
}

/// `chats_state` once the shared sidebar layout's first watch frame has landed with no record,
/// this device imported its order and the host confirmed the import.
pub(crate) fn shared_layout_state(n: usize) -> State {
    shared_layout_from(chats_state(n))
}

/// `s` in a runtime once the shared sidebar layout's first watch frame has landed (as
/// `with_shared_layout`).
pub(crate) fn shared_layout_runtime(s: State) -> Runtime<State> {
    runtime_with(shared_layout_from(s), (1280.0, 800.0))
}

/// `s` once the shared sidebar layout's first watch frame has landed with no record, this device
/// imported its order and the host confirmed the import.
fn shared_layout_from(mut s: State) -> State {
    let key = crate::sidebar_sync::KEY;
    s.apply(Output::WatchState { watch: WsWatchName::Store, scope: key.into(), state: json!({ "exists": false }) });
    confirm_write(&mut s);
    s
}

/// Confirm the newest layout write on `s` that still waits for its reply, as the host would.
/// A write the test already confirmed does not count: an action that sends no write fails here
/// rather than passing on the last one's reply, which the host would ignore.
pub(crate) fn confirm_write(s: &mut State) {
    let (call, value) = s
        .session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreWrite, payload, .. }
                if payload["key"] == crate::sidebar_sync::KEY
                    && matches!(s.session.sync.pending.get(call), Some(crate::sync::Pending::WriteSidebarLayout(_))) =>
            {
                Some((*call, payload["value"].clone()))
            }
            _ => None,
        })
        .expect("an outstanding layout write");
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 2, "value": value }))) });
}

/// The newest write of the shared sidebar layout: its call and stored value.
pub(crate) fn layout_write(s: &State) -> Option<(u64, serde_json::Value)> {
    use client::ws::Command;
    use troupe_protocol::ws::WsRequestType;
    s.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind: WsRequestType::StoreWrite, payload, .. } if payload["key"] == crate::sidebar_sync::KEY => {
            Some((*call, payload["value"].clone()))
        }
        _ => None,
    })
}

/// [`confirm_write`] on a runtime, then draw again.
pub(crate) fn confirm_layout_write(rt: &mut Runtime<State>) {
    confirm_write(&mut rt.state);
    rt.frame(0.016);
}

#[test]
fn the_agents_watch_starts_with_the_connection() {
    let s = connected();
    assert!(
        s.session.sync.sent.iter().any(|command| matches!(command, Command::Watch { watch, .. } if *watch == WsWatchName::Agents)),
        "settings sign-in prompts do not wait for a workspace record"
    );
}

#[test]
fn the_mcp_registry_is_read_with_the_connection() {
    let s = connected();
    let reads = |s: &State| {
        s.session.sync
            .sent
            .iter()
            .filter(|c| matches!(c, Command::Call { kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == model::settings::mcp::KEY))
            .count()
    };
    assert_eq!(reads(&s), 1, "a new chat starts with the registry's servers before Connectors opens");
}

#[test]
fn the_registry_waits_for_the_saved_selection_then_selects_it() {
    let mut s = connected();
    s.apply(projects_frame());
    assert!(
        names(&s).is_empty(),
        "held until the device's selection is read"
    );
    s.apply(read_reply(2, json!("p-b")));
    assert!(names(&s).is_empty(), "held until the project prefs are read");
    s.apply(read_reply(3, Value::Null));
    assert_eq!(names(&s), ["alpha", "beta", "gamma"]);
    assert_eq!(s.active_project().map(|p| p.name.as_str()), Some("beta"));
}

#[test]
fn a_device_without_a_selection_lands_on_the_host_default() {
    let mut s = connected();
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, Value::Null));
    s.apply(projects_frame());
    assert_eq!(s.active_project().map(|p| p.name.as_str()), Some("alpha"));
}

#[test]
fn the_saved_layout_hydrates_the_shell() {
    let mut s = connected();
    s.apply(read_reply(1, json!({ "version": 3, "railExpanded": false, "sidePanelVisible": true, "sidePanelWidth": 420 })));
    assert_eq!(s.layout.status, model::shell_layout::Status::Ready);
    assert!(!s.layout.record.rail_expanded);
    assert_eq!(s.layout.record.side_panel_width, 420.0);
}

/// A state with every read answered: the seeded projects, no saved settings, and one chat in
/// alpha.
pub(crate) fn loaded() -> State {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    let chat = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "How does the web client decide", "lastActivityAt": 0.0 });
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([chat]))) });
    s
}

pub(crate) fn runtime_with(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(state, view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

pub(crate) fn runtime_at(size: (f32, f32)) -> Runtime<State> {
    runtime_with(loaded(), size)
}

fn runtime() -> Runtime<State> {
    runtime_at((1280.0, 800.0))
}

pub(crate) fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

/// [`tap`], then lets what it opened finish animating in (a sheet slides up, a menu scales in)
/// before the next tap aims inside it.
pub(crate) fn tap_settled(rt: &mut Runtime<State>, key: &str) {
    tap(rt, key);
    rt.settle_all();
    rt.frame(0.048);
}

/// Runs the consent arming poll for the cards on screen, then again past the arming delay, as
/// the app's poll does: the test runtime has no poll of its own.
pub(crate) fn arm_consents(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.consent_arm_tick(s.now);
        s.now += model::consent_arm::ARM_DELAY;
        s.consent_arm_tick(s.now);
        true
    });
    rt.frame(0.016);
}

pub(crate) fn present(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn the_rail_lists_the_server_projects_and_switches_between_them() {
    let mut rt = runtime();
    for id in ["p-a", "p-b", "p-c"] {
        assert!(present(&rt, &format!("project-item-{id}")), "row for {id}");
    }
    tap(&mut rt, "project-item-p-c");
    assert_eq!(
        rt.state.active_project().map(|p| p.name.as_str()),
        Some("gamma")
    );
}

#[test]
fn a_chat_without_a_title_still_lists_every_chat_in_the_rail() {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    // `list_persisted_sessions` from a v0.6.0 host: a chat nobody has prompted yet has a null title.
    let untitled = json!({
        "storageKey": "d982272d", "sessionId": "chat-untitled", "stableAgentNamespace": "config:custom-chat-scenario",
        "projectId": "p-b", "cwd": "/w/beta", "title": null, "createdAt": 1795765631829u64,
        "lastActivityAt": 1795765631845u64, "status": "active", "messageCount": 0, "toolCount": 0,
        "lastSeq": 1, "discovered": false, "resumeEligible": true
    });
    let titled = json!({
        "storageKey": "d4f43b84", "sessionId": "chat-1", "stableAgentNamespace": "config:custom-chat-scenario",
        "projectId": "p-a", "cwd": "/w/alpha", "title": "How does the web client decide",
        "titleSource": "derived_first_message", "createdAt": 1795765627438u64,
        "lastActivityAt": 1795765631675u64, "status": "active", "messageCount": 11, "toolCount": 12,
        "lastSeq": 131, "discovered": false, "resumeEligible": true
    });
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([untitled, titled]))) });
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert!(present(&rt, "rail-chat-chat-1"), "alpha's chat row");
    assert!(present(&rt, "rail-chat-chat-untitled"), "beta's untitled chat row");
    assert_eq!(rt.state.session.chats.get("chat-untitled").map(model::chats::Chat::label), Some("Untitled Chat"));
}

#[test]
fn the_tool_strip_opens_switches_and_closes_the_side_panel() {
    let mut rt = runtime();
    assert!(!present(&rt, "side-panel"));
    tap(&mut rt, "tool-strip-changes");
    settle_from(&mut rt, 2.0);
    assert!(present(&rt, "side-panel-changes"));
    tap(&mut rt, "tool-strip-github");
    assert!(present(&rt, "side-panel-github"));
    assert_eq!(rt.state.layout.tab("p-a"), model::shell_layout::Tab::Github);
    tap(&mut rt, "tool-strip-github");
    assert!(!present(&rt, "side-panel"));
}

#[test]
fn the_rail_collapses_to_its_icon_column_and_expands_again() {
    let mut rt = runtime();
    assert!(present(&rt, "rail-resize"));
    tap(&mut rt, "rail-toggle");
    assert!(!rt.state.layout.record.rail_expanded);
    assert!(!present(&rt, "rail-resize"));
    tap(&mut rt, "rail-toggle");
    assert!(rt.state.layout.record.rail_expanded);
}

#[test]
fn the_rail_scrolls_with_no_bar() {
    let mut rt = runtime_at((1280.0, 360.0));
    settle_from(&mut rt, 2.0);
    let rail = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-scroll")).expect("the rail").rect;
    let bars = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("thumb") && e.rect[0] < rail[0] + rail[2]);
    assert!(bars.into_iter().all(|e| e.fill.a == 0.0), "nothing drawn at the edge");
    let top = |rt: &Runtime<State>| rt.find("rail-new-chat").map(|(_, y)| y);
    let before = top(&rt);
    rt.wheel(100.0, 200.0, -80.0);
    settle_from(&mut rt, 4.0);
    assert_ne!(top(&rt), before, "it still scrolls");
}

#[test]
fn a_hash_that_names_no_screen_routes_to_not_found() {
    assert_eq!(crate::Route::from_hash(""), crate::Route::Workspace);
    assert_eq!(crate::Route::from_hash("#/"), crate::Route::Workspace);
    assert_eq!(
        crate::Route::from_hash("#/nowhere"),
        crate::Route::NotFound("/nowhere".to_owned())
    );
}

fn failed(call: u64) -> Output {
    Output::Reply {
        call,
        result: Err(troupe_protocol::ws::WsError {
            code: "INTERNAL".into(),
            message: "disk full".into(),
            details: None,
        }),
    }
}

/// Alpha selected and shown, every read `begin` sent answered (calls 1 to 7): its workspace
/// record is read with call 8 and its terminals with call 9.
pub(crate) fn showing_alpha() -> State {
    let mut s = connected();
    s.apply(read_reply(2, json!("p-a")));
    for call in [3, 4, 5] {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    s
}

fn tab_kinds(s: &State) -> Vec<String> {
    let mut kinds = Vec::new();
    let mut stack = vec![s.session.workspace.tree().root.clone()];
    while let Some(node) = stack.pop() {
        match node {
            model::workspace::PaneNode::Leaf(leaf) => {
                kinds.extend(leaf.tabs.iter().map(|tab| tab.id().to_owned()));
            }
            model::workspace::PaneNode::Split(split) => stack.extend(split.children),
        }
    }
    kinds
}

#[test]
fn a_workspace_record_that_failed_to_read_is_never_written_over() {
    let mut s = showing_alpha();
    s.apply(failed(8));
    assert_eq!(s.session.workspace.project(), Some("p-a"), "a fresh workspace still shows");
    s.session.workspace.focus_pane("elsewhere");
    s.persist_workspace();
    assert_eq!(s.workspace_writes(), Vec::<&str>::new());
}

#[test]
fn a_workspace_record_that_does_not_decode_is_never_written_over() {
    let mut s = showing_alpha();
    s.apply(read_reply(8, json!({ "openFiles": "not a list" })));
    s.apply(read_reply(9, Value::Null));
    s.persist_workspace();
    assert_eq!(s.workspace_writes(), Vec::<&str>::new());
}

#[test]
fn saved_terminal_tabs_survive_while_no_terminal_is_live() {
    let mut s = showing_alpha();
    let record = json!({
        "openFiles": [], "activeFilePath": null, "expandedDirs": [], "activeTabId": "term-t1",
        "paneLayout": { "type": "leaf", "id": "l1", "activeTabId": "term-t1", "tabs": [
            { "type": "terminal", "terminalId": "t1" }, { "type": "git", "id": "git-/w/alpha", "cwd": "/w/alpha" }
        ] },
        "activePaneId": "l1"
    });
    s.apply(read_reply(8, record));
    s.apply(read_reply(9, json!({ "activeTerminalId": "t1", "terminals": [{ "id": "t1", "name": "Terminal 1", "shell": "bash", "cwd": "/w/alpha" }], "updatedAt": "2026-11-24T00:00:00Z" })));
    assert_eq!(tab_kinds(&s), ["term-t1", "git-/w/alpha"]);
    s.persist_workspace();
    assert_eq!(s.workspace_writes(), ["p-a"]);
}

#[test]
fn a_failed_workspace_write_is_sent_again_with_the_same_value() {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.persist_workspace();
    assert_eq!(s.workspace_writes(), ["p-a"]);
    s.apply(failed(10));
    s.session.workspace.revision += 1;
    s.persist_workspace();
    assert_eq!(s.workspace_writes(), ["p-a"], "the same record goes out again");
}

#[cfg(not(target_os = "macos"))]
/// What `Cx::chrome_insets` reports on Windows over the 44 point titlebar the desktop app
/// declares: three 46 point caption buttons at the right edge.
fn windows_caption(rt: &mut Runtime<State>) {
    let mut insets = rune::ChromeInsets::default();
    insets.trailing = 138.0;
    insets.height = 44.0;
    rt.set_chrome_insets(insets);
    settle_from(rt, 0.05);
}

/// The app's whole poll, as a window runs it before a frame, then the frame.
pub(crate) fn polled(rt: &mut Runtime<State>) {
    let now = rt.state.now + 0.1;
    rt.update_if(|s, tx| {
        crate::poll(s, now, tx);
        true
    });
    rt.frame(now);
}

/// Frames for a second from `start`, so layout springs come to rest.
fn settle_from(rt: &mut Runtime<State>, start: f64) {
    for n in 0..20 {
        rt.frame(start + f64::from(n) * 0.05);
    }
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

#[cfg(not(target_os = "macos"))]
/// The controls the caption buttons, at the top-right of a 1280 point window, would cover.
fn under_caption(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && (e.focusable || matches!(e.role, "button" | "tab" | "menuitem" | "link")))
        .filter(|e| {
            let [x, y, w, h] = e.rect;
            w > 0.0 && h > 0.0 && x + w > 1280.0 - 138.0 && y < 44.0
        })
        .map(|e| e.key.or(e.label).unwrap_or(e.path))
        .collect()
}

// Simulates Windows chrome; on macOS `Caption::read` ignores the titlebar height.
#[cfg(not(target_os = "macos"))]
#[test]
fn windows_caption_buttons_sit_over_the_tool_strip_and_cover_no_control() {
    let mut rt = runtime();
    assert_eq!(rect(&rt, "tool-strip-explorer")[1], 6.0, "no caption: the strip starts at the top");
    assert_eq!(rect(&rt, "tool-strip-changes")[1], 50.0, "the next view clears the top row's hairline");
    assert!(!present(&rt, "titlebar-band"));
    windows_caption(&mut rt);
    assert_eq!(rect(&rt, "tool-strip-explorer")[1], 50.0, "6 below the top row's 44");
    assert_eq!(under_caption(&rt), Vec::<String>::new(), "main area top row");
    tap(&mut rt, "tool-strip-changes");
    settle_from(&mut rt, 2.0);
    assert!(present(&rt, "side-panel-changes"));
    assert_eq!(under_caption(&rt), Vec::<String>::new(), "side panel header");
}

// Simulates Windows chrome; on macOS `Caption::read` ignores the titlebar height.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_screen_without_the_shell_keeps_a_drag_band_under_windows_caption_buttons() {
    let mut s = loaded();
    s.route = crate::Route::NotFound("/nowhere".to_owned());
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(!present(&rt, "titlebar-band"));
    let before = rect(&rt, "return-to-workspace");
    windows_caption(&mut rt);
    assert_eq!(rect(&rt, "titlebar-band"), [0.0, 0.0, 1280.0, 44.0]);
    assert_eq!(rect(&rt, "return-to-workspace")[1], before[1] + 22.0, "centred in 44 less height");
}


#[test]
fn a_divider_line_separates_the_rail_from_the_main_area() {
    let rt = runtime();
    let rail = rect(&rt, "shell-rail");
    let row = rect(&rt, "shell-row");
    let main = rect(&rt, "shell-main");
    assert_eq!(row[0], rail[0] + rail[2], "the shell row starts at the rail's edge");
    assert_eq!(main[0], row[0] + 1.0, "the main area leaves the 1 pt divider uncovered");
}

#[test]
fn a_chat_tab_reads_host_activity_and_local_unrecoverable_close_as_status() {
    use model::acp::types::SessionStatus;
    use ui::workspace::ChatTabStatus;

    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    s.session.chat.acp.sessions.get_mut("chat-1").expect("the live session").rest.insert("projectId".into(), json!("p-a"));
    s.rail.live.activity.apply(json!({ "sessionId": "chat-1", "busy": true })).unwrap();
    assert_eq!(crate::view::workspace_chat_tab(&s, "chat-1").status, ChatTabStatus::Working);
    s.rail.live.activity.apply(json!({ "sessionId": "chat-1", "busy": true, "unread": true })).unwrap();
    assert_eq!(crate::view::workspace_chat_tab(&s, "chat-1").status, ChatTabStatus::Working, "Working outranks New activity");
    s.rail.live.activity.apply(json!({ "sessionId": "chat-1", "unread": true })).unwrap();
    assert_eq!(crate::view::workspace_chat_tab(&s, "chat-1").status, ChatTabStatus::NewActivity);
    s.rail.live.activity.apply(json!({ "sessionId": "chat-1", "busy": true, "unread": true, "needsYou": true })).unwrap();
    assert_eq!(crate::view::workspace_chat_tab(&s, "chat-1").status, ChatTabStatus::NeedsYou);
    assert!(crate::view::workspace_chat_tab(&s, "chat-1").busy, "a busy chat that needs you keeps its live edge");
    s.rail.live.activity.apply(json!({ "sessionId": "chat-1", "unread": true })).unwrap();
    assert!(!crate::view::workspace_chat_tab(&s, "chat-1").busy, "no turn, no live edge");

    s.rail.live.activity.apply(json!({ "sessionId": "chat-1" })).unwrap();
    s.session.chat.acp.agent_status.insert("agent-1".into(), json!("disconnected"));
    assert_eq!(crate::view::workspace_chat_tab(&s, "chat-1").status, ChatTabStatus::NeedsYou);
    s.session.chat.acp.agent_status.insert("agent-1".into(), json!("connected"));
    {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the live session");
        session.status = SessionStatus::Closed;
        session.last_error = Some(Some("Resume failed: the stored transcript is missing".into()));
    }
    assert_eq!(crate::view::workspace_chat_tab(&s, "chat-1").status, ChatTabStatus::NeedsYou);

    let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the live session");
    session.last_error = Some(None);
    let tab = crate::view::workspace_chat_tab(&s, "chat-1");
    assert_eq!(tab.status, ChatTabStatus::Idle, "a cleanly stopped chat only dims");
    assert!(tab.closed);
}

#[test]
fn a_closed_chat_that_cannot_resume_needs_you_on_its_tab_and_in_the_rail_alike() {
    use model::acp::types::SessionStatus;
    use ui::workspace::ChatTabStatus;

    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the live session");
    session.rest.insert("projectId".into(), json!("p-a"));
    session.status = SessionStatus::Closed;
    session.last_error = Some(Some(model::chat_activity::CODEX_SIGNED_OUT.into()));
    assert_eq!(crate::view::workspace_chat_tab(&s, "chat-1").status, ChatTabStatus::NeedsYou, "Codex signed out cannot resume by itself");
    assert!(s.chat_needs_you("chat-1", true), "the tab reads the shared chatNeedsYou");
    s.rail.live.activity.apply(json!({ "sessionId": "chat-1", "unread": true })).unwrap();
    assert_eq!(s.chat_live_state("chat-1"), model::chat_activity::LiveState::NeedsYou, "and so do its rows, over an unread turn");
    assert_eq!(
        s.needs_you_chats().get("chat-1").map(String::as_str),
        Some("p-a"),
        "so the rail and the phone pill count the same chat"
    );
}

#[test]
fn an_untitled_chat_tab_falls_back_to_its_agent_name() {
    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    s.session.composer.agents = vec![crate::composer::AgentConfig { id: "cfg-a".into(), name: "Claude Code".into(), raw: Value::Null }];
    s.session.composer.namespaces.insert("chat-1".into(), "config:cfg-a".into());
    s.session.chats.list_mut().iter_mut().find(|chat| chat.session_id == "chat-1").expect("the chat").title.clear();
    let tab = model::workspace::Tab::AgentChat { id: "chat-chat-1".into(), session_id: "chat-1".into(), mount_key: None };
    assert_eq!(crate::chat_view::tab_title(&s, &tab).as_deref(), Some("Claude Code"));
    // A listed chat whose title is null reads as the placeholder; it is not a name either.
    s.session.chats.list_mut().iter_mut().find(|chat| chat.session_id == "chat-1").expect("the chat").title = model::chats::UNTITLED_HOST_TITLE.into();
    assert_eq!(crate::chat_view::tab_title(&s, &tab).as_deref(), Some("Claude Code"), "the untitled placeholder falls back to the agent");
    s.session.chat.acp.sessions.get_mut("chat-1").expect("the live session").title = Some("Named chat".into());
    assert_eq!(crate::chat_view::tab_title(&s, &tab).as_deref(), Some("Named chat"), "a live title still wins");
}

/// Gives `session` a settled reply from earlier, so the chat shows its transcript with the
/// composer docked under it rather than its start screen.
pub(crate) fn with_history(s: &mut State, session: &str) {
    let message = json!({ "id": "earlier", "role": "agent", "blocks": [{ "type": "text", "text": "Earlier." }], "streaming": false, "timestamp": 1.0 });
    let message = serde_json::from_value(message).expect("a message");
    s.session.chat.acp.messages.entry(session.to_owned()).or_default().push(message);
}

/// sonner pauses a toast's timer while the pointer rests on the stack: the app's real poll
/// reads the stack's hover state (`toaster`) and holds the clock until the pointer leaves.
#[test]
fn a_hovered_toast_stack_holds_its_timers() {
    use rune::{App, AppSpec};
    use ui::overlay::ToastKind;

    let mut s = loaded();
    // Four seconds from 0.0: it would leave at 4.0 if nothing held it.
    s.toasts.push(0.0, ToastKind::Message, "Saved to Notes", None);
    let mut slot = Some(s);
    let spec = AppSpec { poll: Some(crate::poll), ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, view) };
    let mut rt = App::new(spec).init(move || slot.take().expect("one state")).headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    // The card slides in; let it land before the pointer goes to it. The clock reads 1.0.
    rt.frame(0.5);
    rt.frame(0.5);
    let card = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("toast1") && !e.exiting)
        .expect("the toast card");
    rt.pointer_move(card.rect[0] + card.rect[2] / 2.0, card.rect[1] + card.rect[3] / 2.0);
    // The poll of the next frame (1.016) holds the clock with about 2.98 s left.
    rt.frame(0.016);
    rt.frame(10.0);
    assert!(rt.state.toasts.contains(1), "a toast does not leave under the pointer, 7 s past its time");

    // The pointer leaves for the window's corner and the frames run on until hover settles.
    rt.pointer_move(4.0, 4.0);
    for _ in 0..3 {
        rt.frame(0.016);
    }
    // The clock reads 11.064 and runs again from about 11.03, so the toast leaves near 14.02.
    rt.frame(2.85);
    assert!(rt.state.toasts.contains(1), "the time it had left still runs at 13.914");
    rt.frame(0.2);
    assert!(!rt.state.toasts.contains(1), "leaving the stack starts its clock again: gone by 14.114");
}

#[test]
fn the_rail_header_leaves_room_for_the_traffic_lights() {
    let mut rt = runtime();
    assert!(!present(&rt, "rail-traffic-lights"));
    let mut insets = rune::ChromeInsets::default();
    insets.leading = 82.0;
    insets.height = 44.0;
    rt.set_chrome_insets(insets);
    settle_from(&mut rt, 0.05);
    assert_eq!(rect(&rt, "rail-traffic-lights")[2], 86.0, "the lights and a gap of 4");
}
