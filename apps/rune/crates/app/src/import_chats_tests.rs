use client::ws::{Command, Output};
use model::import_chats::Phase;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use super::IMPORT_CHATS;
use crate::State;
use crate::tests::{loaded, present, runtime_with, tap};

const CLAUDE: &str = "acp-registry:claude-acp";

/// Alpha active with its one chat, and Codex and Claude configured.
fn ready_state() -> State {
    let mut s = loaded();
    s.agents_loaded(Some(json!([
        { "id": "codex", "name": "Codex", "command": "codex-acp" },
        { "id": CLAUDE, "name": "Claude Code", "command": "claude-acp" },
    ])));
    s
}

fn calls(s: &State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn reply(rt: &mut Runtime<State>, kind: WsRequestType, result: Result<Value, WsError>) {
    let (call, _) = calls(&rt.state, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent"));
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: result.clone().map(Some) });
        s.flush_chat();
        true
    });
    rt.frame(rt.state.now + 0.2);
    rt.frame(rt.state.now + 0.4);
}

fn answer(rt: &mut Runtime<State>, kind: WsRequestType, value: Value) {
    reply(rt, kind, Ok(value));
}

fn open(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.open_import_chats();
        s.flush_chat();
        true
    });
    rt.frame(0.1);
}

/// The dialog open on Claude with its agent up and `sessions` listed.
fn listed(sessions: Value) -> Runtime<State> {
    let mut rt = runtime_with(ready_state(), (1280.0, 800.0));
    open(&mut rt);
    assert!(!calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "the agent starts");
    assert_eq!(rt.state.import_config_id().as_deref(), Some(CLAUDE), "Claude is the default agent");
    let capabilities = json!({ "loadSession": true, "sessionCapabilities": { "list": {} } });
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-1", "capabilities": capabilities, "authMethods": [] }));
    let (_, list) = calls(&rt.state, WsRequestType::ListSessions).pop().expect("a page is asked for");
    assert_eq!(list, json!({ "agentId": "agent-1", "cwd": "/w/alpha", "cursor": null, "projectId": "p-a" }));
    answer(&mut rt, WsRequestType::ListSessions, json!({ "sessions": sessions }));
    rt
}

#[test]
fn the_rail_menu_offers_the_import_on_the_open_project() {
    let mut rt = runtime_with(ready_state(), (1280.0, 800.0));
    tap(&mut rt, "rail-add-project");
    assert_eq!(rt.state.overlays.top(), Some(crate::rail::ADD_MENU));
    // New project, New folder group, the separator, then Import chats.
    tap(&mut rt, "add-project-menu-item3");
    assert_eq!(rt.state.overlays.top(), Some(IMPORT_CHATS));
    assert!(present(&rt, "import-chats-loading"), "it looks for chats first");
    assert!(present(&rt, "import-chats-agent-field"), "two agents: the Agent select shows");
}

#[test]
fn a_listing_offers_the_chats_the_history_lacks_and_imports_the_picked_ones() {
    let mut rt = listed(json!([
        { "sessionId": "s-1", "title": "Fix the login", "updatedAt": "2026-11-30T10:00:00Z" },
        { "sessionId": "chat-1", "title": "Already here" },
        { "sessionId": "s-2" },
    ]));
    assert!(present(&rt, "import-chat-s-1"));
    assert!(present(&rt, "import-chat-s-2"));
    assert!(!present(&rt, "import-chat-chat-1"), "a chat the rail lists is not offered");
    assert_eq!(rt.state.import_ui.chats.footer_status().as_deref(), Some("0 selected"));
    tap(&mut rt, "import-chat-s-1");
    assert_eq!(rt.state.import_ui.chats.primary_label(), "Import 1 chat");
    tap(&mut rt, "import-chats-import");
    let (_, import) = calls(&rt.state, WsRequestType::ImportAgentSession).pop().expect("the chat is imported");
    assert_eq!(import["sessionId"], "s-1");
    assert_eq!(import["cwd"], "/w/alpha");
    assert_eq!(import["projectId"], "p-a");
    assert_eq!(import["title"], "Fix the login");
    assert_eq!(import["updatedAt"], 1_796_032_800_000_i64);
    assert_eq!(rt.state.import_ui.chats.footer_status().as_deref(), Some("Importing 1 of 1…"));
    let row = json!({ "sessionId": "s-1", "projectId": "p-a", "title": "Fix the login", "lastActivityAt": 5.0 });
    answer(&mut rt, WsRequestType::ImportAgentSession, row.clone());
    let chat = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "How does the web client decide", "lastActivityAt": 0.0 });
    answer(&mut rt, WsRequestType::ListPersistedSessions, json!([chat, row]));
    assert!(!rt.state.overlays.is_open(IMPORT_CHATS), "every chosen chat came in: the dialog closes");
    assert!(rt.state.session.chats.get("s-1").is_some(), "the rail lists the imported chat");
    assert!(present(&rt, "rail-chat-s-1"));
}

#[test]
fn a_failed_chat_stays_listed_with_its_reason_and_the_rest_leave() {
    let mut rt = listed(json!([{ "sessionId": "s-1", "title": "One" }, { "sessionId": "s-2", "title": "Two" }]));
    tap(&mut rt, "import-chats-all");
    assert_eq!(rt.state.import_ui.chats.selected.len(), 2);
    tap(&mut rt, "import-chats-import");
    answer(&mut rt, WsRequestType::ImportAgentSession, json!({ "sessionId": "s-1" }));
    let error = WsError { code: "acp_error".into(), message: "ACP_IMPORT_INCOMPLETE: replay ended".into(), details: None };
    reply(&mut rt, WsRequestType::ImportAgentSession, Err(error));
    answer(&mut rt, WsRequestType::ListPersistedSessions, json!([]));
    let chats = &rt.state.import_ui.chats;
    assert!(rt.state.overlays.is_open(IMPORT_CHATS));
    assert_eq!(chats.footer_status().as_deref(), Some("1 imported, 1 failed"));
    assert_eq!(chats.row_errors.get("s-2").map(String::as_str), Some("Part of this chat's history could not be read."));
    assert_eq!(chats.primary_label(), "Try again");
    assert!(present(&rt, "import-chat-s-2"));
    assert!(!present(&rt, "import-chat-s-1"), "the imported chat leaves the list");
    // The relisting after the run asks the agent again.
    assert_eq!(calls(&rt.state, WsRequestType::ListSessions).len(), 2);
}

#[test]
fn escape_during_a_run_stops_it_instead_of_closing() {
    let mut rt = listed(json!([{ "sessionId": "s-1" }, { "sessionId": "s-2" }]));
    tap(&mut rt, "import-chats-all");
    tap(&mut rt, "import-chats-import");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.update_if(|s, _| s.close_top());
    rt.frame(1.0);
    assert!(rt.state.overlays.is_open(IMPORT_CHATS), "the dialog stays up");
    assert!(rt.state.import_ui.chats.stopping);
    assert!(present(&rt, "import-chats-stop"));
    answer(&mut rt, WsRequestType::ImportAgentSession, json!({ "sessionId": "s-1" }));
    assert_eq!(calls(&rt.state, WsRequestType::ImportAgentSession).len(), 1, "no other chat starts");
    answer(&mut rt, WsRequestType::ListPersistedSessions, json!([]));
    assert_eq!(rt.state.import_ui.chats.footer_status().as_deref(), Some("1 imported, 1 skipped"));
}

#[test]
fn a_dialog_opened_before_the_agents_load_lists_once_they_arrive() {
    let mut rt = runtime_with(loaded(), (1280.0, 800.0));
    open(&mut rt);
    assert!(present(&rt, "import-chats-no-agent"));
    assert!(calls(&rt.state, WsRequestType::SpawnAgent).is_empty());
    rt.update_if(|s, _| {
        s.agents_loaded(Some(json!([{ "id": CLAUDE, "name": "Claude Code", "command": "claude-acp" }])));
        s.flush_chat();
        true
    });
    rt.frame(0.3);
    assert_eq!(calls(&rt.state, WsRequestType::SpawnAgent).len(), 1, "the listing starts");
    assert!(present(&rt, "import-chats-loading"));
    rt.update_if(|s, _| {
        s.agents_loaded(Some(json!([{ "id": CLAUDE, "name": "Claude Code", "command": "claude-acp" }])));
        true
    });
    assert_eq!(calls(&rt.state, WsRequestType::SpawnAgent).len(), 1, "a listing out is not started twice");
}

#[test]
fn an_agent_that_cannot_list_says_so() {
    let mut rt = runtime_with(ready_state(), (1280.0, 800.0));
    open(&mut rt);
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-1", "capabilities": {}, "authMethods": [] }));
    assert!(present(&rt, "import-chats-unsupported"));
    assert!(calls(&rt.state, WsRequestType::ListSessions).is_empty());
}

#[test]
fn a_listing_that_failed_shows_the_error_and_tries_again() {
    let mut rt = runtime_with(ready_state(), (1280.0, 800.0));
    open(&mut rt);
    let capabilities = json!({ "loadSession": true, "sessionCapabilities": { "list": {} } });
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-1", "capabilities": capabilities, "authMethods": [] }));
    let error = WsError { code: "acp_error".into(), message: "the agent crashed".into(), details: None };
    reply(&mut rt, WsRequestType::ListSessions, Err(error));
    assert!(present(&rt, "import-chats-error"), "{:?}", rt.state.import_ui.chats.phase);
    assert!(rt.state.toasts.visible().is_empty(), "the error shows in the dialog, not as a send toast");
    tap(&mut rt, "import-chats-retry");
    assert_eq!(calls(&rt.state, WsRequestType::ListSessions).len(), 2);
}

#[test]
fn the_phone_drawer_opens_the_import() {
    let mut rt = runtime_with(ready_state(), (390.0, 844.0));
    rt.update_if(|s, _| {
        s.overlays.open(crate::DRAWER);
        true
    });
    rt.frame(0.2);
    tap(&mut rt, "drawer-import");
    assert_eq!(rt.state.overlays.top(), Some(IMPORT_CHATS));
    assert!(!rt.state.overlays.is_open(crate::DRAWER), "the drawer closes first");
    assert!(present(&rt, "import-chats-dialog"));
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect
}

fn reply_call(rt: &mut Runtime<State>, call: u64, value: Value) {
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Ok(Some(value.clone())) });
        s.flush_chat();
        true
    });
    rt.frame(rt.state.now + 0.2);
}

fn history(id: &str, config: &str) -> Value {
    json!({
        "metadata": { "id": id, "agentId": "agent-old", "agentConfigId": config, "cwd": "/w/alpha", "projectId": "p-a", "title": "Old chat", "status": "closed" },
        "messages": [],
        "toolCalls": [],
    })
}

fn indexed_config(s: &State, id: &str) -> Option<Value> {
    s.session.chat.acp.session_index.iter().find(|e| e.get("id").and_then(Value::as_str) == Some(id)).and_then(|e| e.get("agentConfigId").cloned())
}

#[test]
fn an_older_chat_opened_after_an_import_listing_keeps_its_agent_config() {
    let mut rt = listed(json!([{ "sessionId": "s-1" }]));
    assert!(rt.state.session.chat.acp.session_index.iter().all(|e| e.get("id") != Some(&json!("chat-1"))), "the listing writes no index rows");
    rt.update_if(|s, _| {
        s.chat_payload("chat-1".into(), Ok(Some(history("chat-1", "codex"))));
        true
    });
    assert_eq!(indexed_config(&rt.state, "chat-1"), Some(json!("codex")));
}

#[test]
fn a_chat_an_index_reload_listed_still_gains_its_agent_config() {
    let mut rt = listed(json!([{ "sessionId": "s-1" }]));
    tap(&mut rt, "import-chat-s-1");
    tap(&mut rt, "import-chats-import");
    answer(&mut rt, WsRequestType::ImportAgentSession, json!({ "sessionId": "s-1" }));
    let row = json!({ "sessionId": "s-1", "projectId": "p-a", "lastActivityAt": 5.0 });
    answer(&mut rt, WsRequestType::ListPersistedSessions, json!([row]));
    assert!(rt.state.session.chat.acp.session_index.iter().any(|e| e.get("id") == Some(&json!("s-1"))), "the reload indexed the chat");
    rt.update_if(|s, _| {
        s.chat_payload("s-1".into(), Ok(Some(history("s-1", CLAUDE))));
        true
    });
    assert_eq!(indexed_config(&rt.state, "s-1"), Some(json!(CLAUDE)));
}

#[test]
fn a_read_only_server_shows_the_rail_import_off() {
    let mut state = ready_state();
    state.first_run.gate = crate::first_run::Gate::Ok;
    state.first_run.writes = model::setup::Writes::Refused;
    let mut rt = runtime_with(state, (1280.0, 800.0));
    tap(&mut rt, "rail-add-project");
    assert!(present(&rt, "add-project-menu-item3"), "the item still shows");
    tap(&mut rt, "add-project-menu-item3");
    assert!(!rt.state.overlays.is_open(IMPORT_CHATS), "a read-only server opens no import");
}

#[test]
fn a_run_closed_midway_never_touches_the_next_run() {
    let mut rt = listed(json!([{ "sessionId": "s-1" }, { "sessionId": "s-2" }]));
    tap(&mut rt, "import-chats-all");
    tap(&mut rt, "import-chats-import");
    let (first, _) = calls(&rt.state, WsRequestType::ImportAgentSession).pop().expect("the first run sends");
    rt.update_if(|s, _| {
        s.close(IMPORT_CHATS);
        true
    });
    assert!(!rt.state.import_ui.chats.open);
    // The dialog opens again on the live agent and a second run starts.
    open(&mut rt);
    answer(&mut rt, WsRequestType::ListSessions, json!({ "sessions": [{ "sessionId": "s-2" }] }));
    tap(&mut rt, "import-chat-s-2");
    tap(&mut rt, "import-chats-import");
    let (second, payload) = calls(&rt.state, WsRequestType::ImportAgentSession).pop().expect("the second run sends");
    assert_ne!(first, second);
    assert_eq!(payload["sessionId"], "s-2");
    // The first run's chat lands: it was stopped, so it ends and reloads the index.
    reply_call(&mut rt, first, json!({ "sessionId": "s-1" }));
    let (reload, _) = calls(&rt.state, WsRequestType::ListPersistedSessions).pop().expect("the first run reloads");
    reply_call(&mut rt, reload, json!([]));
    let chats = &rt.state.import_ui.chats;
    assert!(rt.state.overlays.is_open(IMPORT_CHATS), "the first run does not close the dialog");
    assert!(chats.importing, "the second run is still going");
    assert_eq!(chats.progress, 0);
    assert_eq!(chats.summary, None);
    assert_eq!(chats.footer_status().as_deref(), Some("Importing 1 of 1…"));
    // The second run ends on its own answer.
    reply_call(&mut rt, second, json!({ "sessionId": "s-2" }));
    answer(&mut rt, WsRequestType::ListPersistedSessions, json!([]));
    assert!(!rt.state.overlays.is_open(IMPORT_CHATS));
}

#[test]
fn closing_the_drawer_under_the_dialog_stops_the_run() {
    let mut rt = listed(json!([{ "sessionId": "s-1" }, { "sessionId": "s-2" }]));
    tap(&mut rt, "import-chats-all");
    tap(&mut rt, "import-chats-import");
    rt.update_if(|s, _| {
        // A dialog over the drawer, carried away by a project pick.
        s.overlays.close(IMPORT_CHATS);
        s.overlays.open(crate::DRAWER);
        s.overlays.open(IMPORT_CHATS);
        assert_eq!(s.overlays.top(), Some(IMPORT_CHATS));
        s.close_drawer_raw();
        true
    });
    assert!(!rt.state.import_ui.chats.open, "the dialog closed through `import_closed`");
    answer(&mut rt, WsRequestType::ImportAgentSession, json!({ "sessionId": "s-1" }));
    assert_eq!(calls(&rt.state, WsRequestType::ImportAgentSession).len(), 1, "the stopped run starts no other chat");
}

#[test]
fn a_config_change_lists_again() {
    let mut rt = listed(json!([{ "sessionId": "s-1" }]));
    rt.update_if(|s, _| {
        s.agents_loaded(Some(json!([{ "id": "codex", "name": "Codex", "command": "codex-acp" }])));
        s.flush_chat();
        true
    });
    rt.frame(1.0);
    assert_eq!(rt.state.import_config_id().as_deref(), Some("codex"));
    assert_eq!(rt.state.import_ui.chats.phase, Some(model::import_chats::Phase::Loading), "Claude went: Codex lists");
    assert_eq!(calls(&rt.state, WsRequestType::SpawnAgent).len(), 2);
}

#[test]
fn removing_the_last_agent_drops_the_listing() {
    let mut rt = listed(json!([{ "sessionId": "s-1" }]));
    tap(&mut rt, "import-chat-s-1");
    assert!(rt.state.import_ui.chats.can_import());
    let token = rt.state.import_ui.chats.listing;
    rt.update_if(|s, _| {
        s.agents_loaded(Some(json!([])));
        true
    });
    rt.frame(1.0);
    let chats = &rt.state.import_ui.chats;
    assert!(!chats.can_import(), "the removed agent's chats cannot be imported");
    assert_ne!(chats.listing, token, "a late reply of the old listing is dropped");
    assert!(present(&rt, "import-chats-no-agent"));
}

#[test]
fn the_phone_agent_select_is_full_width_with_a_touch_trigger() {
    let mut rt = runtime_with(ready_state(), (390.0, 844.0));
    open(&mut rt);
    rt.frame(0.5);
    let trigger = rect(&rt, "import-chats-agent-trigger");
    let field = rect(&rt, "import-chats-agent-field");
    assert_eq!(trigger[3], 44.0);
    assert!((trigger[2] - field[2]).abs() < 0.5, "trigger {} vs field {}", trigger[2], field[2]);
}

#[test]
fn an_agent_that_did_not_start_says_why_and_can_be_tried_again() {
    let mut rt = runtime_with(ready_state(), (1280.0, 800.0));
    open(&mut rt);
    let error = WsError { code: "agent_unavailable".into(), message: "claude-acp not found".into(), details: None };
    reply(&mut rt, WsRequestType::SpawnAgent, Err(error));
    assert_eq!(rt.state.import_ui.chats.phase, Some(Phase::Error("claude-acp not found".into())), "no error name");
    let spawns = calls(&rt.state, WsRequestType::SpawnAgent).len();
    tap(&mut rt, "import-chats-retry");
    assert_eq!(calls(&rt.state, WsRequestType::SpawnAgent).len(), spawns + 1);
}

#[test]
fn an_agent_that_went_away_during_the_listing_can_be_tried_again() {
    let mut rt = runtime_with(ready_state(), (1280.0, 800.0));
    open(&mut rt);
    let capabilities = json!({ "loadSession": true, "sessionCapabilities": { "list": {} } });
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-1", "capabilities": capabilities, "authMethods": [] }));
    rt.update_if(|s, _| {
        s.session.chat.acp.agent_status.insert("agent-1".into(), json!("disconnected"));
        true
    });
    answer(&mut rt, WsRequestType::ListSessions, json!({ "sessions": [] }));
    assert!(present(&rt, "import-chats-unavailable"), "{:?}", rt.state.import_ui.chats.phase);
    let spawns = calls(&rt.state, WsRequestType::SpawnAgent).len();
    tap(&mut rt, "import-chats-retry");
    assert!(present(&rt, "import-chats-loading"));
    assert_eq!(calls(&rt.state, WsRequestType::SpawnAgent).len(), spawns + 1, "a new agent starts");
}

/// Imports `s-1`, which ran in `cwd`, with the project's worktree `feat` picked. Its branch is
/// `renamed` by the time the import starts.
fn import_on_a_worktree(cwd: &str, renamed: &str) -> Value {
    let mut s = ready_state();
    let folder = "/w/alpha/.termul/worktrees/feat";
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.is_git_repo = Some(true);
    project.client.worktrees = Some(vec![model::prefs::Worktree {
        id: "wt-1".into(),
        name: "feat".into(),
        branch: "feat".into(),
        path: folder.into(),
        created_at: "t".into(),
        outside_project_root: None,
    }]);
    s.layout.record.worktree_pick_by_project.insert("p-a".into(), folder.into());
    let mut rt = runtime_with(s, (1280.0, 800.0));
    open(&mut rt);
    let capabilities = json!({ "loadSession": true, "sessionCapabilities": { "list": {} } });
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-1", "capabilities": capabilities, "authMethods": [] }));
    answer(&mut rt, WsRequestType::ListSessions, json!({ "sessions": [{ "sessionId": "s-1", "title": "One", "cwd": cwd }] }));
    tap(&mut rt, "import-chat-s-1");
    rt.update_if(|s, _| {
        if renamed != "feat" {
            // Another client renamed it: the host tells every client.
            let payload = json!({ "worktreePath": folder, "oldBranch": "feat", "newBranch": renamed });
            let delta = json!({ "changed": [], "event": "worktree_branch_renamed", "payload": payload });
            s.apply(Output::WatchDelta { watch: WsWatchName::ChatHistory, scope: String::new(), delta });
        }
        true
    });
    tap(&mut rt, "import-chats-import");
    calls(&rt.state, WsRequestType::ImportAgentSession).pop().expect("the chat is imported").1
}

#[test]
fn a_chat_of_a_worktree_is_imported_with_its_worktree() {
    let import = import_on_a_worktree("/w/alpha/.termul/worktrees/feat", "feat");
    assert_eq!(import["worktreePath"], "/w/alpha/.termul/worktrees/feat");
    assert_eq!(import["worktreeBranch"], "feat");
}

#[test]
fn an_import_names_the_branch_the_worktree_has_now() {
    let import = import_on_a_worktree("/w/alpha/.termul/worktrees/feat", "feat-login");
    assert_eq!(import["worktreeBranch"], "feat-login");
}

#[test]
fn a_chat_of_another_folder_does_not_get_the_worktree() {
    let import = import_on_a_worktree("/w/alpha", "feat");
    assert!(import.get("worktreePath").is_none(), "{import}");
}
