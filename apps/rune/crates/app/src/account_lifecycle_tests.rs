//! The Account lifecycle of Claude chats: removal, cold open, sign-in, handoff, project env.

use client::ws::Output;
use model::settings::accounts::Provider;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType as W};
use ui::composer::account_chip::AccountAct;
use ui::composer::selector::SelectorAct;

use crate::State;
use crate::composer::Host;
use crate::composer_accounts_tests::{answer, calls, claude_chat, claude_snapshot, reopen, settle};
use crate::settings_accounts::Target;

const CHAT: &str = "chat-1";
const CLAUDE: &str = "acp-registry:claude-acp";
const OLD_OUT: &str = "The Claude account \"Old\" is not signed in. Sign in to it in Settings → Accounts, then retry.";

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        f(s);
        true
    });
    settle(rt);
}

fn refuse(rt: &mut Runtime<State>, kind: W, code: &str, message: &str) {
    let (call, _) = calls(&rt.state, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent"));
    let error = WsError { code: code.into(), message: message.into(), details: None };
    act(rt, |s| s.apply(Output::Reply { call, result: Err(error) }));
}

fn count(rt: &Runtime<State>, kind: W) -> usize {
    calls(&rt.state, kind).len()
}

fn last(rt: &Runtime<State>, kind: W) -> Value {
    calls(&rt.state, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent")).1
}

fn pending(rt: &Runtime<State>, kind: W) -> bool {
    calls(&rt.state, kind).last().is_some_and(|(call, _)| rt.state.session.sync.pending.contains_key(call))
}

fn payload() -> Value {
    json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "agentConfigId": CLAUDE, "cwd": "/work", "projectId": "p-a",
            "title": "Chat", "status": "closed", "createdAt": 5, "lastSeq": 2 },
        "messages": [{ "id": "turn:1", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hi" }] }],
        "toolCalls": [],
        "switches": [],
    })
}

/// Answers the reads of a reopen up to its spawn.
fn read_history(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        if pending(rt, W::GetSessionPayloadTail) {
            answer(rt, W::GetSessionPayloadTail, payload());
        }
        if pending(rt, W::ListAgents) {
            answer(rt, W::ListAgents, json!([]));
        }
    }
}

fn toasts(rt: &Runtime<State>) -> Vec<String> {
    rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && (e.text.as_deref() == Some(words) || e.label.as_deref() == Some(words)))
}

fn event(rt: &mut Runtime<State>, event: Value) {
    act(rt, |s| s.acp_step(serde_json::from_value(event).expect("event")));
}

fn listed(rt: &mut Runtime<State>, snapshot: Value) {
    act(rt, |s| s.accounts_reload(Provider::Claude));
    answer(rt, W::ListClaudeAccounts, snapshot);
}

fn remove_work(rt: &mut Runtime<State>) {
    act(rt, |s| {
        s.accounts_open_remove(Target { provider: Provider::Claude, id: "work".into(), name: "Work".into() });
        s.accounts_confirm_remove();
    });
}

fn epoch(rt: &Runtime<State>) -> u64 {
    rt.state.session.chat.acp.credential_epoch(CLAUDE, "p-a")
}

#[test]
fn removing_a_projects_account_restarts_its_chats_and_renews_credentials() {
    let mut rt = claude_chat();
    listed(&mut rt, claude_snapshot(json!({}), json!({ "p-a": "work" })));
    remove_work(&mut rt);
    answer(&mut rt, W::RemoveClaudeAccount, json!({ "movedProjectIds": ["p-a"], "movedChatIds": [] }));
    assert_eq!(count(&rt, W::CloseSession), 1, "the chat restarts");
    assert_eq!(epoch(&rt), 1, "agents of the removed account take no new chats");
    answer(&mut rt, W::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    assert_eq!(count(&rt, W::CloseSession), 1, "once");
}

#[test]
fn removing_the_default_account_restarts_the_chats_that_followed_it() {
    let mut rt = claude_chat();
    let mut snapshot = claude_snapshot(json!({}), json!({}));
    snapshot["defaultAccountId"] = json!("work");
    listed(&mut rt, snapshot);
    remove_work(&mut rt);
    answer(&mut rt, W::RemoveClaudeAccount, json!({ "movedProjectIds": [], "movedChatIds": [] }));
    assert_eq!(count(&rt, W::CloseSession), 1);
    assert_eq!(epoch(&rt), 1);
}

#[test]
fn removing_a_chats_own_account_restarts_it_on_the_projects() {
    let mut rt = claude_chat();
    listed(&mut rt, claude_snapshot(json!({ CHAT: "work" }), json!({})));
    remove_work(&mut rt);
    answer(&mut rt, W::RemoveClaudeAccount, json!({ "movedProjectIds": [], "movedChatIds": [CHAT] }));
    assert_eq!(count(&rt, W::CloseSession), 1);
    answer(&mut rt, W::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    assert!(last(&rt, W::SpawnAgent)["sessionId"].is_null(), "the chat follows its project now");
}

#[test]
fn removing_an_unused_account_restarts_nothing() {
    let mut rt = claude_chat();
    remove_work(&mut rt);
    answer(&mut rt, W::RemoveClaudeAccount, json!({ "movedProjectIds": [], "movedChatIds": [] }));
    assert_eq!(count(&rt, W::CloseSession), 0);
    assert_eq!(epoch(&rt), 0);
}

#[test]
fn a_chat_the_host_stopped_after_a_removal_reopens_once() {
    let mut rt = claude_chat();
    listed(&mut rt, claude_snapshot(json!({}), json!({ "p-a": "work" })));
    act(&mut rt, |s| s.session.chat.acp.sessions.get_mut(CHAT).expect("chat").active_turn = true);
    remove_work(&mut rt);
    answer(&mut rt, W::RemoveClaudeAccount, json!({ "movedProjectIds": ["p-a"], "movedChatIds": [] }));
    assert_eq!(count(&rt, W::CloseSession), 0, "the turn goes on");
    event(&mut rt, json!({ "_onSessionClosed": { "agentId": "agent-1", "sessionId": CHAT } }));
    reopen(&mut rt, "agent-2");
    assert_eq!(count(&rt, W::SpawnAgent), 1);
    assert_eq!(count(&rt, W::CloseSession), 0);
    assert!(rt.state.session.composer.account_chips.restarts.is_empty());
}

/// A cold start: the chat opens from its history before any account list is here.
fn cold_open() -> Runtime<State> {
    let mut rt = claude_chat();
    act(&mut rt, |s| s.acp_step(model::acp::Event::CloseSession(CHAT.into())));
    answer(&mut rt, W::CloseSession, json!({}));
    act(&mut rt, |s| {
        s.account_group_mut(Provider::Claude).snapshot = None;
        s.reopen_chat(CHAT);
    });
    read_history(&mut rt);
    rt
}

#[test]
fn a_cold_open_starts_its_first_agent_on_the_chats_account() {
    let mut rt = cold_open();
    assert_eq!(count(&rt, W::SpawnAgent), 0, "no agent starts before the account list");
    assert!(pending(&rt, W::ListClaudeAccounts), "the list is asked for");
    answer(&mut rt, W::ListClaudeAccounts, claude_snapshot(json!({ CHAT: "work" }), json!({})));
    assert_eq!(last(&rt, W::SpawnAgent)["sessionId"], CHAT);
    answer(&mut rt, W::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": { "loadSession": true }, "authMethods": [] }));
    answer(&mut rt, W::LoadSession, json!({}));
    settle(&mut rt);
    assert_eq!(count(&rt, W::CloseSession), 1, "only the close before the open: no second restart");
    assert_eq!(count(&rt, W::SpawnAgent), 1);
}

#[test]
fn a_cold_open_goes_on_when_the_list_fails_or_never_comes() {
    let mut rt = cold_open();
    refuse(&mut rt, W::ListClaudeAccounts, "internal", "no list");
    assert_eq!(last(&rt, W::SpawnAgent)["sessionId"], CHAT, "the host still picks the chat's account");

    let mut rt = cold_open();
    assert_eq!(count(&rt, W::SpawnAgent), 0);
    act(&mut rt, |s| s.now += 11.0);
    assert_eq!(last(&rt, W::SpawnAgent)["sessionId"], CHAT);
}

/// The chat's reopen is refused because its Account is signed out.
fn signed_out_chat(message: &str) -> Runtime<State> {
    let mut rt = claude_chat();
    listed(&mut rt, claude_snapshot(json!({ CHAT: "old" }), json!({})));
    act(&mut rt, |s| s.acp_step(model::acp::Event::CloseSession(CHAT.into())));
    answer(&mut rt, W::CloseSession, json!({}));
    act(&mut rt, |s| s.reopen_chat(CHAT));
    read_history(&mut rt);
    refuse(&mut rt, W::SpawnAgent, "claude_account_signed_out", message);
    rt.frame(rt.state.now + 0.5);
    rt
}

fn finish_sign_in(rt: &mut Runtime<State>) {
    answer(rt, W::StartClaudeLinkLogin, json!({ "url": "https://claude.ai/login" }));
    act(rt, |s| {
        s.accounts_ui.add.as_mut().expect("the dialog").code = rune::TextEdit::new("code");
        s.accounts_finish_link();
    });
    answer(rt, W::FinishClaudeLinkLogin, json!({}));
}

#[test]
fn a_signed_out_chat_signs_in_to_its_account_and_resumes() {
    let mut rt = signed_out_chat(OLD_OUT);
    assert!(shows(&rt, "Sign in"), "the stopped notice offers Sign in");
    crate::tests::tap(&mut rt, "chat-stopped-chat-1-action");
    settle(&mut rt);
    assert_eq!(last(&rt, W::StartClaudeLinkLogin), json!({ "accountId": "old" }));
    assert!(rt.elements().iter().any(|e| e.path.contains("account-add")), "the sign-in dialog shows over the workspace");
    let reads = count(&rt, W::GetSessionPayloadTail);
    finish_sign_in(&mut rt);
    assert!(rt.state.accounts_ui.add.is_none());
    assert_eq!(count(&rt, W::GetSessionPayloadTail), reads + 1, "the chat resumes");
}

#[test]
fn the_signed_out_code_is_enough_whatever_its_words() {
    for (message, account) in [
        ("Claude Code CLI is not signed in. Sign in to it in Settings → Accounts, then retry.", "personal"),
        ("Sign in to Claude again.", "old"),
    ] {
        let mut rt = signed_out_chat(message);
        assert!(shows(&rt, "Sign in"), "{message}");
        crate::tests::tap(&mut rt, "chat-stopped-chat-1-action");
        assert_eq!(last(&rt, W::StartClaudeLinkLogin), json!({ "accountId": account }), "{message}");
    }
}

#[test]
fn a_profile_from_the_project_env_offers_no_account_sign_in() {
    let rt = signed_out_chat("The Claude profile set by CLAUDE_CONFIG_DIR in the project environment is not signed in. Run `claude auth login` with that CLAUDE_CONFIG_DIR, then retry.");
    assert!(!shows(&rt, "Sign in"));
    assert!(shows(&rt, "Resume chat"));
}

#[test]
fn the_pickers_setup_signs_in_to_the_projects_account() {
    let mut rt = claude_chat();
    let host = Host::Launcher("p-a".into());
    listed(&mut rt, claude_snapshot(json!({}), json!({ "p-a": "old" })));
    act(&mut rt, |s| {
        s.session.composer.picked = Some(CLAUDE.into());
        s.draft_mut(&host);
        let cwd = s.selector_ctx(&host).cwd;
        let error = json!({ "category": "auth", "label": "Authentication required", "detail": OLD_OUT });
        s.session.chat.acp.prepare_chat_errors.insert(model::acp::State::prepare_key(CLAUDE, &cwd), error);
        let mut tx = rune::Tx::default();
        s.selector_act(&host, SelectorAct::Open(true), &mut tx);
        s.selector_act(&host, SelectorAct::OpenSetup(CLAUDE.into()), &mut tx);
    });
    let method = {
        let draft = rt.state.draft(&host).expect("draft");
        let setup = rt.state.selector_setup_view(&host, draft).expect("the setup step");
        setup.sign_in.expect("a sign-in without a live agent").methods[0].clone()
    };
    assert_eq!(method.name, "Sign in");
    act(&mut rt, |s| s.selector_act(&host, SelectorAct::SignInMethod { config_id: CLAUDE.into(), method_id: method.id.clone() }, &mut rune::Tx::default()));
    assert_eq!(last(&rt, W::StartClaudeLinkLogin), json!({ "accountId": "old" }));
    let spawns = count(&rt, W::SpawnAgent);
    finish_sign_in(&mut rt);
    assert_eq!(count(&rt, W::SpawnAgent), spawns + 1, "the agent starts again");
}

/// The chat moves to Work and its resume on the new agent is refused.
fn refused_move(code: &str, message: &str) -> Runtime<State> {
    let mut rt = claude_chat();
    act(&mut rt, |s| s.account_chip_act(&Host::Chat(CHAT.into()), "claude", AccountAct::Choose(Some("work".into()))));
    answer(&mut rt, W::SetChatClaudeAccount, json!({ "applied": true }));
    answer(&mut rt, W::CloseSession, json!({}));
    read_history(&mut rt);
    answer(&mut rt, W::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": { "sessionCapabilities": { "resume": {} } }, "authMethods": [] }));
    refuse(&mut rt, W::ResumeSession, code, message);
    rt
}

#[test]
fn a_session_the_new_account_lacks_continues_in_a_new_one() {
    let mut rt = refused_move("not_found", "Resource not found");
    assert!(toasts(&rt).contains(&"This account could not resume the chat".to_owned()), "{:?}", toasts(&rt));
    assert!(!toasts(&rt).contains(&"Could not send your message".to_owned()));
    assert_eq!(last(&rt, W::CreateSession)["agentId"], "agent-2", "on the agent of the chat's account");
    answer(&mut rt, W::CreateSession, json!({ "sessionId": "chat-2" }));
    let marker = last(&rt, W::RecordAgentSwitch);
    assert_eq!((&marker["sessionId"], &marker["fromConfigId"], &marker["toConfigId"]), (&json!(CHAT), &json!(CLAUDE), &json!(CLAUDE)));
    assert!(marker["summaryText"].as_str().is_some_and(|t| t.contains("hi")), "{marker}");
    answer(&mut rt, W::RecordAgentSwitch, Value::Null);
    assert_eq!(last(&rt, W::SendPrompt)["sessionId"], "chat-2");
    answer(&mut rt, W::SendPrompt, json!({ "receipt": "accepted" }));
    settle(&mut rt);
    assert_eq!(last(&rt, W::SetChatClaudeAccount), json!({ "projectId": "p-a", "sessionId": "chat-2", "accountId": "work" }));
    assert!(rt.state.session.chat.acp.runs_own_account_launch("chat-2", CLAUDE), "the agent is the new chat's");
    answer(&mut rt, W::SetChatClaudeAccount, json!({ "applied": true }));
    answer(&mut rt, W::ListClaudeAccounts, claude_snapshot(json!({ CHAT: "work", "chat-2": "work" }), json!({})));
    assert!(rt.state.session.composer.account_chips.restarts.is_empty());
    assert!(toasts(&rt).contains(&"This chat now uses Work".to_owned()), "{:?}", toasts(&rt));
}

#[test]
fn another_resume_failure_starts_no_new_session() {
    let rt = refused_move("not_implemented", "boom");
    assert_eq!(count(&rt, W::CreateSession), 0);
    assert!(toasts(&rt).contains(&"Could not restart this chat on Work".to_owned()), "{:?}", toasts(&rt));
}

#[test]
fn a_spawn_carries_the_projects_env_and_both_halves() {
    let mut rt = claude_chat();
    act(&mut rt, |s| {
        s.agents_loaded(Some(json!([{ "id": CLAUDE, "name": "Claude Code", "command": "claude-acp", "env": { "OWN": "1" } }])));
        let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("project");
        project.client.env_vars = Some(vec![model::prefs::EnvVar { key: "P".into(), value: "a".into(), is_secret: None }]);
        s.restart_chat(CHAT, None);
    });
    answer(&mut rt, W::CloseSession, json!({}));
    read_history(&mut rt);
    let spawn = last(&rt, W::SpawnAgent);
    assert_eq!(spawn["config"]["env"], json!({ "P": "a", "OWN": "1" }));
    assert_eq!((&spawn["agentEnv"], &spawn["projectEnv"]), (&json!({ "OWN": "1" }), &json!({ "P": "a" })));

    act(&mut rt, |s| {
        s.session.composer.launching = Some(crate::launch::Launch {
            project_id: "p-a".into(),
            pane: None,
            spawn: json!({ "config": { "configId": CLAUDE, "name": "Claude Code", "command": "claude-acp", "env": { "OWN": "1" } }, "projectId": "p-a" }),
            worktree_progress: None, worktree: None, handoff: None, replaces: None,
            config_id: CLAUDE.into(),
            cwd: "/work".into(),
            send: ui::composer::Send::Text { text: String::new() },
            saved: None,
        });
        s.launch_spawn();
    });
    let spawn = last(&rt, W::SpawnAgent);
    assert_eq!(spawn["config"]["env"], json!({ "P": "a", "OWN": "1" }), "a launch gets it too");
    assert_eq!(spawn["projectEnv"], json!({ "P": "a" }));
}
