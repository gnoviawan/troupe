//! A launch that fails keeps its chat with a banner and Retry (`finalizeChatLaunch`'s catch,
//! `retryFailedLaunch`), where it used to roll back to the launcher with a toast.

use client::ws::Command;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::new_chat::{QUICK, QuickView};
use crate::tests::{read_reply, showing_alpha};

fn ready() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A", "command": "a" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-a", "mode": "acp" })));
    s.session.chat.acp.mcp_servers_loaded = true;
    s
}

fn calls(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn chat_tabs(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect()
}

fn toast_titles(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn refused(message: &str, code: &str) -> WsError {
    WsError { code: code.into(), message: message.into(), details: None }
}

/// Sends "go" from the launcher of `project` and answers the spawn with `error`.
fn failed_launch(s: &mut State, project: &str, error: WsError) {
    if project == QUICK {
        s.open_new_quick_chat("test");
    } else {
        s.open_new_chat(None, None, "test");
    }
    let host = Host::Launcher(project.into());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    s.launch_spawned(Err(error));
}

fn failed_id(s: &State) -> String {
    s.session.chat.acp.sessions.keys().find(|id| s.session.chat.acp.is_failed_launch(id)).cloned().expect("a failed launch")
}

#[test]
fn a_failed_spawn_keeps_the_chat_with_its_prompt_and_no_rollback_toast() {
    let mut s = ready();
    failed_launch(&mut s, "p-a", refused("ACP_AUTH_REQUIRED: sign in first", "agent_auth_required"));
    let id = failed_id(&s);
    assert_eq!(chat_tabs(&s), [id.clone()], "the failed chat opens in a tab");
    let session = &s.session.chat.acp.sessions[&id];
    assert_eq!(session.last_error.clone().flatten().as_deref(), Some("Authentication required: ACP_AUTH_REQUIRED: sign in first"));
    let shown: Vec<_> = s.session.chat.acp.messages[&id].iter().flat_map(|m| m.blocks.iter()).filter_map(|b| b["text"].as_str()).collect();
    assert_eq!(shown, ["go"], "the prompt the user sent stays in the transcript");
    assert_eq!(s.draft(&Host::Launcher("p-a".into())).map(|d| d.edit.text.as_str()).unwrap_or(""), "", "the draft went into the chat");
    assert!(s.session.composer.launching.is_none());
    assert!(!toast_titles(&s).iter().any(|t| t == "Could not start the chat"), "the banner is the surface, not a toast");
    assert!(s.can_retry_failed_launch(&id), "the banner offers Retry");
    assert!(!s.can_retry_stopped(&id), "it is not a crashed chat's Resume");
    assert!(s.session.chat.loaded.contains(&id), "nothing is read from the host for it");
}

#[test]
fn a_failed_session_create_keeps_the_chat_too() {
    let mut s = ready();
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Err(refused("session/new timed out", "timeout")));
    let id = failed_id(&s);
    assert_eq!(s.session.chat.acp.sessions[&id].last_error.clone().flatten().as_deref(), Some("Session setup timed out: session/new timed out"));
    assert!(calls(&s, WsRequestType::KillAgent).len() <= 1);
}

#[test]
fn a_failed_quick_launch_keeps_its_chat_in_the_quick_view() {
    let mut s = ready();
    failed_launch(&mut s, QUICK, refused("boom", "failed"));
    let id = failed_id(&s);
    assert_eq!(s.new_chat.quick, Some(QuickView::Chat(id.clone())));
    assert_eq!(s.session.chat.acp.sessions[&id].rest["kind"], json!("quick"));
}

/// Back must not stop at the failed launch, which is gone once its retry worked.
#[test]
fn a_retried_quick_chat_takes_over_the_failed_ones_address() {
    let mut s = ready();
    failed_launch(&mut s, QUICK, refused("boom", "failed"));
    let id = failed_id(&s);
    s.chat_route_sync();
    s.retry_failed_launch(&id);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    s.chat_route_sync();
    assert_eq!(s.new_chat.quick, Some(QuickView::Chat("chat-9".into())));
    use model::chat_route::{Write, chat_hash};
    assert_eq!(s.session.chat_route.writes, [Write::Push(chat_hash(&id)), Write::Replace("#/c/chat-9".into())]);
}

#[test]
fn retry_runs_the_launch_again_and_the_new_chat_takes_the_tab() {
    let mut s = ready();
    failed_launch(&mut s, "p-a", refused("boom", "failed"));
    let id = failed_id(&s);
    let spawns = calls(&s, WsRequestType::SpawnAgent).len();
    s.retry_failed_launch(&id);
    assert_eq!(calls(&s, WsRequestType::SpawnAgent).len(), spawns + 1, "the agent is spawned again");
    assert!(s.session.chat.acp.sessions[&id].last_error == Some(None), "the banner is gone while it starts");
    assert!(!s.can_retry_failed_launch(&id));
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    assert_eq!(chat_tabs(&s), ["chat-9"], "the new chat takes the failed chat's tab");
    assert!(!s.session.chat.acp.sessions.contains_key(&id), "the failed chat is gone");
    let prompts = calls(&s, WsRequestType::SendPrompt);
    assert_eq!(prompts.len(), 1, "the first prompt goes once");
    assert_eq!(prompts[0]["sessionId"], "chat-9");
}

#[test]
fn a_retry_that_fails_again_keeps_the_same_chat_and_one_bubble() {
    let mut s = ready();
    failed_launch(&mut s, "p-a", refused("first", "failed"));
    let id = failed_id(&s);
    s.retry_failed_launch(&id);
    s.launch_spawned(Err(refused("second", "failed")));
    assert_eq!(failed_id(&s), id, "the same chat");
    assert_eq!(s.session.chat.acp.sessions[&id].last_error.clone().flatten().as_deref(), Some("Setup failed: second"));
    assert_eq!(s.session.chat.acp.messages[&id].len(), 1, "no second bubble");
    assert!(s.can_retry_failed_launch(&id));
    assert_eq!(chat_tabs(&s), [id], "still one tab");
    assert!(s.session.composer.launching.is_none());
}

#[test]
fn retry_waits_while_another_launch_runs() {
    let mut s = ready();
    failed_launch(&mut s, "p-a", refused("boom", "failed"));
    let id = failed_id(&s);
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    s.draft_mut(&host).edit.insert("another");
    s.composer_send(&host);
    assert!(s.session.composer.launching.is_some());
    let spawns = calls(&s, WsRequestType::SpawnAgent).len();
    s.retry_failed_launch(&id);
    assert_eq!(calls(&s, WsRequestType::SpawnAgent).len(), spawns, "nothing starts");
    assert!(toast_titles(&s).iter().any(|t| t == "A chat is still starting"));
    assert!(s.can_retry_failed_launch(&id), "the chat keeps its Retry");
}

#[test]
fn a_called_off_retry_leaves_the_chat_failed_with_its_retry() {
    let mut s = ready();
    failed_launch(&mut s, "p-a", refused("boom", "failed"));
    let id = failed_id(&s);
    s.retry_failed_launch(&id);
    s.cancel_launch("test");
    assert!(s.session.chat.acp.is_failed_launch(&id));
    assert_eq!(s.session.chat.acp.sessions[&id].last_error.clone().flatten().as_deref(), Some("The chat did not start."));
}

#[test]
fn text_typed_in_the_failed_chat_is_still_in_the_new_chats_composer() {
    let mut s = ready();
    failed_launch(&mut s, "p-a", refused("boom", "failed"));
    let id = failed_id(&s);
    s.draft_mut(&Host::Chat(id.clone())).edit.insert("also check the logs");
    s.retry_failed_launch(&id);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    assert_eq!(s.draft(&Host::Chat("chat-9".into())).map(|d| d.edit.text.as_str()), Some("also check the logs"));
    assert_eq!(s.draft(&Host::Chat(id)).map(|d| d.edit.text.as_str()).unwrap_or(""), "", "the failed chat's composer is empty");
}

/// What the user writes in the chat while its launch fails and is tried again.
#[test]
fn messages_queued_behind_a_failed_launch_go_after_its_first_prompt_when_the_retry_works() {
    for picks in [false, true] {
        let mut s = ready();
        failed_launch(&mut s, "p-a", refused("boom", "failed"));
        let id = failed_id(&s);
        let write = |s: &mut State, text: &str| {
            let host = Host::Chat(id.clone());
            s.draft_mut(&host).edit.insert(text);
            s.composer_send(&host);
        };
        write(&mut s, "one");
        write(&mut s, "two");
        s.retry_failed_launch(&id);
        // The composer waits for the retry: this stays in it.
        write(&mut s, "three");
        if picks {
            s.session.composer.restart_shown.insert(id.clone(), json!({ "modeId": "plan" }));
        }
        s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
        s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
        s.flush_chat();
        let queue: Vec<_> = s.session.chat.acp.prompt_queues["chat-9"].iter().map(|item| item["blocks"][0]["text"].clone()).collect();
        assert_eq!(queue, ["one", "two"], "picks: {picks}");
        assert_eq!(s.draft(&Host::Chat("chat-9".into())).map(|d| d.edit.text.as_str()), Some("three"));
        assert!(!s.session.chat.acp.prompt_queues.contains_key(&id));
        let sent: Vec<_> = calls(&s, WsRequestType::SendPrompt).iter().map(|p| p["content"][0]["text"].clone()).collect();
        assert!(sent.is_empty() || sent == ["go"], "nothing goes before the first prompt: {sent:?}");
        assert_eq!(sent.is_empty(), picks, "the first prompt waits for picks that are being applied");
    }
}

fn rows(s: &State, project: &str) -> Vec<(String, String)> {
    s.session.chats.of_project(project).map(|c| (c.session_id.clone(), c.label().to_owned())).filter(|(id, _)| id.starts_with("launch-")).collect()
}

/// The host never heard of it, so its next list doesn't hold it.
#[test]
fn a_failed_launch_keeps_a_row_until_it_works_or_is_deleted() {
    let mut s = ready();
    failed_launch(&mut s, "p-a", refused("boom", "failed"));
    let id = failed_id(&s);
    s.failed_launch_rows_tick();
    assert_eq!(rows(&s, "p-a"), [(id.clone(), "go".to_owned())]);
    let rev = s.session.chats.rev();
    s.failed_launch_rows_tick();
    assert_eq!(s.session.chats.rev(), rev, "nothing changed, nothing is drawn again");
    s.session.chats.replace(Vec::new());
    assert_eq!(rows(&s, "p-a").len(), 1, "a list of the host leaves it");

    let tab = chat_tabs(&s);
    assert_eq!(tab, [id.clone()]);
    let leaf = model::workspace::leaves(s.session.workspace.root()).into_iter().flat_map(|l| &l.tabs).find(|t| matches!(t, model::workspace::Tab::AgentChat { .. })).map(|t| t.id().to_owned()).expect("its tab");
    s.session.workspace.step(model::workspace::Event::RemoveTab(leaf));
    let asked = s.session.sync.sent.len();
    s.open_chat(&id);
    assert_eq!(chat_tabs(&s), [id.clone()], "its row opens it again");
    assert!(s.can_retry_failed_launch(&id));
    let kinds: Vec<_> = s.session.sync.sent[asked..].iter().filter_map(|c| match c { Command::Call { kind, payload, .. } if payload["sessionId"] == id.as_str() => Some(*kind), _ => None }).collect();
    assert_eq!(kinds, [], "the host is asked nothing about it");

    let chat = s.session.chats.get(&id).cloned().expect("the row");
    assert!(!crate::rail_menus::can_rename(&chat) && s.chat_arrange("p-a", &id).is_none(), "nothing is stored for it on the host");

    s.retry_failed_launch(&id);
    s.failed_launch_rows_tick();
    assert_eq!(rows(&s, "p-a").len(), 1, "it stays while Retry starts the agent");
    s.launch_spawned(Err(refused("boom", "failed")));
    s.failed_launch_rows_tick();
    assert_eq!(rows(&s, "p-a").len(), 1);

    s.acp_step(model::acp::Event::DeleteHistorySession(id.clone()));
    s.failed_launch_rows_tick();
    assert!(rows(&s, "p-a").is_empty() && chat_tabs(&s).is_empty());
    assert!(calls(&s, WsRequestType::DeleteSession).is_empty(), "there is nothing to delete on the host");
}

#[test]
fn a_launch_whose_retry_works_leaves_one_row_only() {
    let mut s = ready();
    failed_launch(&mut s, "p-a", refused("boom", "failed"));
    let id = failed_id(&s);
    s.failed_launch_rows_tick();
    s.retry_failed_launch(&id);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    s.failed_launch_rows_tick();
    assert!(rows(&s, "p-a").is_empty(), "the chat that started has its own row");
}

#[test]
fn a_failed_quick_chat_is_listed_with_the_quick_chats() {
    let mut s = ready();
    failed_launch(&mut s, QUICK, refused("boom", "failed"));
    s.failed_launch_rows_tick();
    assert_eq!(s.session.chats.quick().map(|c| c.session_id.clone()).collect::<Vec<_>>(), [failed_id(&s)]);
}

#[test]
fn the_apps_poll_lists_a_failed_launch() {
    let mut rt = crate::tests::runtime_with(ready(), (1280.0, 800.0));
    rt.update_if(|s, _| {
        failed_launch(s, "p-a", refused("boom", "failed"));
        true
    });
    crate::tests::polled(&mut rt);
    let id = failed_id(&rt.state);
    assert!(rt.find(&format!("rail-chat-{id}")).is_some(), "its row is drawn");
}

/// Delete while Retry starts the agent: the late replies start nothing.
#[test]
fn a_chat_deleted_during_its_retry_sends_nothing() {
    for spawned in [false, true] {
        let mut s = ready();
        failed_launch(&mut s, "p-a", refused("boom", "failed"));
        let id = failed_id(&s);
        s.retry_failed_launch(&id);
        if spawned {
            s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
        }
        let seq = s.session.composer.launch_seq;
        s.delete_chat(&id, crate::rail_delete::DeleteScope::Older);
        assert!(s.session.composer.launching.is_none() && s.session.composer.launch_seq != seq, "spawned {spawned}: late replies are for nobody");
        s.failed_launch_rows_tick();
        assert!(rows(&s, "p-a").is_empty() && chat_tabs(&s).is_empty());
        assert!(calls(&s, WsRequestType::SendPrompt).is_empty());
    }
}

/// Its tab closes and opens again: the host has no history of it to ask for.
#[test]
fn a_failed_launch_opened_again_reads_no_history_and_cannot_be_reloaded() {
    let mut rt = crate::tests::runtime_with(ready(), (1280.0, 800.0));
    rt.state.session.host = Some(crate::host::Host::quiet());
    rt.update_if(|s, _| {
        failed_launch(s, "p-a", refused("boom", "failed"));
        true
    });
    crate::tests::polled(&mut rt);
    let id = failed_id(&rt.state);
    let tab = model::workspace::leaves(rt.state.session.workspace.root()).into_iter().flat_map(|l| &l.tabs).find(|t| matches!(t, model::workspace::Tab::AgentChat { .. })).map(|t| t.id().to_owned()).expect("its tab");
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::RemoveTab(tab));
        true
    });
    for _ in 0..3 {
        crate::tests::polled(&mut rt);
    }
    rt.update_if(|s, _| {
        s.open_chat(&id);
        true
    });
    for _ in 0..3 {
        crate::tests::polled(&mut rt);
    }
    assert_eq!(chat_tabs(&rt.state), [id.clone()]);
    let about_it = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { payload, .. } if payload["sessionId"] == id.as_str())).count();
    assert_eq!(about_it(&rt.state), 0);
    assert_eq!(rt.state.session.chat.acp.reload_blocked_reason(&id), Some("This chat cannot be reloaded."));
    assert!(rt.state.can_retry_failed_launch(&id));
}

/// The user picked an agent, so its name and icon show from the moment of Send, before any agent runs, and stay on a chat
/// whose launch failed. The first agent of the list would be the wrong one.
#[test]
fn a_launch_shows_the_agent_it_starts_before_that_agent_runs_and_after_it_failed() {
    let mut s = ready();
    s.agents_loaded(Some(json!([
        { "id": "cfg-a", "name": "A", "command": "a", "icon": "bundled:a" },
        { "id": "cfg-b", "name": "B", "command": "b", "icon": "bundled:b" },
    ])));
    s.session.composer.picked = Some("cfg-b".into());
    let shown = |s: &State, host: &Host| {
        let data = crate::agent_icons::shown_data(s, host).expect("an agent");
        (s.shown_agent_name(host), data.agent_id, data.icon)
    };
    let picked = (Some("B".to_owned()), Some("cfg-b".to_owned()), Some("bundled:b".to_owned()));
    s.open_new_chat(None, None, "test");
    let launcher = Host::Launcher("p-a".into());
    s.draft_mut(&launcher).edit.insert("go");
    s.composer_send(&launcher);
    assert!(s.session.composer.launching.is_some(), "the launch runs, with no agent yet");
    assert_eq!(shown(&s, &launcher), picked, "while it starts");
    s.launch_spawned(Err(refused("boom", "failed")));
    let failed = Host::Chat(failed_id(&s));
    assert_eq!(shown(&s, &failed), picked, "on the chat that failed");
}

fn untrusted() -> WsError {
    refused("Workspace Trust Required: Cursor needs your permission", "not_implemented")
}

fn launch_refused(s: &mut State) {
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Err(untrusted()));
}

#[test]
fn trusting_a_folder_sends_the_launch_again() {
    let mut s = ready();
    launch_refused(&mut s);
    assert!(s.session.composer.launching.is_some(), "the launch waits for the answer");
    assert!(calls(&s, WsRequestType::KillAgent).is_empty());
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    assert!(crate::tests::present(&rt, "folder-trust-path"));
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(focused.as_deref(), Some("cancel"), "a second Enter does not trust the folder");
    crate::tests::tap(&mut rt, "confirm");
    let mut s = rt.state;
    let sent = calls(&s, WsRequestType::CreateSession);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].get("trustWorkspace").is_none());
    assert_eq!(sent[1]["trustWorkspace"], json!(true));
    // A second refusal ends the launch.
    s.launch_created("agent-2".into(), Vec::new(), Err(untrusted()));
    assert!(s.session.composer.launching.is_none());
}

#[test]
fn declining_trust_fails_the_launch_and_a_cancelled_launch_drops_the_question() {
    let mut s = ready();
    launch_refused(&mut s);
    s.answer_folder_trust(false);
    let id = failed_id(&s);
    let error = s.session.chat.acp.sessions[&id].last_error.clone().flatten().unwrap();
    assert!(error.contains(crate::agent_auth::folder_trust::DECLINED), "{error}");

    let mut s = ready();
    launch_refused(&mut s);
    s.cancel_launch("test");
    s.folder_trust_tick();
    assert_eq!(calls(&s, WsRequestType::KillAgent).len(), 1);
    s.answer_folder_trust(true);
    assert_eq!(calls(&s, WsRequestType::CreateSession).len(), 1);
}

#[test]
fn only_a_durable_model_session_asks_for_trust() {
    let create = |ephemeral| model::acp::Effect::NewSession {
        agent_id: "agent-3".into(),
        cwd: "/w".into(),
        mcp_servers: Vec::new(),
        ephemeral,
        promotable: ephemeral,
        project_id: None,
        worktree_path: None,
        worktree_branch: None,
        session_kind: None,
        additional_directories: Vec::new(),
        create: 1,
        retried: false,
    };
    let mut s = ready();
    assert!(!s.hold_command_for_trust(&create(true), &untrusted()));
    s.agent_command_settled(create(false), Err(untrusted()));
    s.answer_folder_trust(true);
    assert_eq!(calls(&s, WsRequestType::CreateSession)[0]["trustWorkspace"], json!(true));
    // The retry is over, so the same agent may ask again.
    s.agent_command_settled(create(false), Ok(Some(json!({ "sessionId": "s-9" }))));
    assert!(s.hold_command_for_trust(&create(false), &untrusted()));
    s.answer_folder_trust(true);
    assert!(!s.hold_command_for_trust(&create(false), &untrusted()), "a second refusal is final");
}

#[test]
fn a_launch_passes_over_a_warm_session_that_waits_for_trust() {
    let mut s = ready();
    let create = model::acp::Effect::NewSession {
        agent_id: "agent-3".into(),
        cwd: "/w".into(),
        mcp_servers: Vec::new(),
        ephemeral: true,
        promotable: true,
        project_id: None,
        worktree_path: None,
        worktree_branch: None,
        session_kind: None,
        additional_directories: Vec::new(),
        create: 1,
        retried: false,
    };
    s.note_held_back_session(&create, Some(&json!({ "sessionId": "free" })));
    assert!(!s.pass_over_held_back("k", "free"));
    s.agent_command_settled(create, Ok(Some(json!({ "sessionId": "held", "folderTrustPending": true }))));
    s.session.chat.acp.prepared_sessions.insert("k".into(), "held".into());
    assert!(s.pass_over_held_back("k", "held"));
    assert!(!s.session.chat.acp.prepared_sessions.contains_key("k"));
    assert!(!s.pass_over_held_back("k", "held"));
}

#[test]
fn the_trust_question_names_the_agent_that_asks() {
    use crate::agent_auth::folder_trust::copy;
    let ask = |why: &str| copy(&format!("Workspace Trust Required: {why}"));
    let claude = ask("Claude needs your permission to use the settings in /w.");
    assert!(claude.contains("Claude settings") && !claude.contains("Cursor"));
    assert!(ask("Cursor needs your permission to work in /w.").starts_with("Cursor can run code"));
    assert!(ask("Another agent asks").starts_with("The agent can run code"));
}

fn opencode_launch(s: &mut State) {
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    let capabilities = json!({ "_meta": { "troupe/opencode": { "version": "2.7.0" } } });
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2", "capabilities": capabilities }))));
}

fn opencode_untrusted() -> WsError {
    refused("Workspace Trust Required: OpenCode needs your permission to use the config in /w.", "not_implemented")
}

#[test]
fn an_opencode_launch_offers_the_trust_question() {
    let mut s = ready();
    opencode_launch(&mut s);
    assert_eq!(calls(&s, WsRequestType::CreateSession)[0]["askFolderTrust"], json!(true));
    assert!(crate::agent_auth::folder_trust::copy(&opencode_untrusted().message).contains("OpenCode config"));
    s.launch_created("agent-2".into(), Vec::new(), Err(opencode_untrusted()));
    s.answer_folder_trust(true);
    assert_eq!(calls(&s, WsRequestType::CreateSession)[1]["trustWorkspace"], json!(true));
}

/// Not a check: renders the question to `opencode-trust.png` in the temp dir.
#[test]
#[ignore]
fn opencode_trust_png() {
    let mut s = ready();
    opencode_launch(&mut s);
    s.launch_created("agent-2".into(), Vec::new(), Err(opencode_untrusted()));
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.frame(rt.state.now + 2.0);
    rt.frame(rt.state.now + 4.0);
    let px = rt.capture_subtree_pixels("folder-trust-dialog").unwrap();
    let (w, h) = px.size();
    image::save_buffer(std::env::temp_dir().join("opencode-trust.png"), &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
}
