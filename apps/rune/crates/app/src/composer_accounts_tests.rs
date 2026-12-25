//! The account chips at work: a Claude chat's chip, a pick of the chat's own Account that
//! restarts it on a fresh agent keyed to the chat, a busy chat that moves after its turn, the
//! launcher's Project pick, and the Antigravity tier in the menu.

use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer::Host;

const CHAT: &str = "chat-1";
const CLAUDE: &str = "acp-registry:claude-acp";
const ANTIGRAVITY: &str = "acp-registry:antigravity-acp";

pub(crate) fn calls(s: &State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

/// What the app's poll runs between frames: the chat effects and the chips' tick.
pub(crate) fn settle(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.flush_chat();
        s.account_chips_tick(s.now);
        s.limits_tick(s.now);
        s.compact_tick(s.now);
        s.flush_chat();
        true
    });
    rt.frame(rt.state.now + 0.3);
}

pub(crate) fn answer(rt: &mut Runtime<State>, kind: WsRequestType, result: Value) {
    let (call, _) = calls(&rt.state, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent"));
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Ok(Some(result.clone())) });
        true
    });
    settle(rt);
}

pub(crate) fn claude_snapshot(chat_accounts: Value, project_accounts: Value) -> Value {
    json!({
        "accounts": [
            { "id": "personal", "name": "Personal", "builtin": true, "signedIn": true },
            { "id": "work", "name": "Work", "builtin": false, "signedIn": true },
            { "id": "old", "name": "Old", "builtin": false, "signedIn": false }
        ],
        "defaultAccountId": "personal",
        "projectAccounts": project_accounts,
        "chatAccounts": chat_accounts,
        "autoSwitch": false
    })
}

/// A launched Claude chat in `/work` with its tab open, and its account list read.
pub(crate) fn claude_chat() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.agents_loaded(Some(json!([
        { "id": CLAUDE, "name": "Claude Code", "command": "claude-acp" },
        { "id": ANTIGRAVITY, "name": "Antigravity", "command": "antigravity" },
    ])));
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        let launch = crate::launch::Launch {
            project_id: "p-a".into(),
            pane: None,
            spawn: serde_json::Value::Null,
            worktree_progress: None, worktree: None, handoff: None, replaces: None,
            config_id: CLAUDE.into(),
            cwd: "/work".into(),
            send: ui::composer::Send::Text { text: String::new() },
        };
        s.install_launched_chat(CHAT, "agent-1", &launch);
        // As `launch_created` records a launched chat.
        s.session.composer.namespaces.insert(CHAT.into(), format!("config:{CLAUDE}"));
        s.session.composer.launched.insert(CHAT.into(), crate::composer::Launched { project_id: "p-a".into(), cwd: "/work".into() });
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
        s.sync_chats();
        true
    });
    settle(&mut rt);
    assert_eq!(calls(&rt.state, WsRequestType::ListClaudeAccounts).len(), 1, "the chip reads the account list");
    assert_eq!(calls(&rt.state, WsRequestType::ListClaudeUsage).len(), 1, "and the usage");
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({}), json!({})));
    let usage = json!({ "usage": [{ "accountId": "personal", "status": "ok", "subscriptionType": "max", "checkedAt": 0, "message": null,
        "windows": [{ "kind": "session", "group": "session", "scope": null, "percent": 42, "resetsAt": null, "severity": null }] }] });
    answer(&mut rt, WsRequestType::ListClaudeUsage, usage);
    rt
}

/// The chat's model chip, and the account in the panel it opens.
const CHIP: &str = "composer-chat-chat-1-agent";
const ACCOUNT: &str = "composer-chat-chat-1-account";

/// Picks Work from the panel's account list.
fn pick_work(rt: &mut Runtime<State>) {
    crate::tests::tap(rt, CHIP);
    crate::tests::tap(rt, ACCOUNT);
    crate::tests::tap(rt, &format!("{ACCOUNT}-row-work"));
}

fn chip_label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label.clone())
}

#[test]
fn a_claude_chat_shows_the_account_it_runs_with_its_five_hour_use() {
    let mut rt = claude_chat();
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with(ACCOUNT))), "the toolbar has no chip of its own");
    crate::tests::tap(&mut rt, CHIP);
    let label = chip_label(&rt, ACCOUNT).expect("the model panel shows the chat's Claude account");
    assert_eq!(label, "Claude account: Personal, 5-hour 42% used. Change account");
    let view = rt.state.account_view(&Host::Chat(CHAT.into())).expect("an account");
    let rows: Vec<(Option<&str>, &str, bool, bool)> =
        view.rows.iter().map(|r| (r.id.as_deref(), r.detail.as_str(), r.checked, r.disabled)).collect();
    assert_eq!(
        rows,
        [
            (None, "Uses Personal", true, false),
            (Some("personal"), "Max · 5-hour 42%", false, false),
            (Some("work"), "Signed in", false, false),
            (Some("old"), "Signed out · sign in from Manage accounts", false, true),
        ],
        "the chat follows its project; a signed-out account cannot be picked"
    );
}

#[test]
fn picking_its_own_account_restarts_the_chat_on_an_agent_keyed_to_it() {
    let mut rt = claude_chat();
    pick_work(&mut rt);
    let (_, set) = calls(&rt.state, WsRequestType::SetChatClaudeAccount).pop().expect("the pick goes to the host");
    assert_eq!(set, json!({ "projectId": "p-a", "sessionId": CHAT, "accountId": "work", "expectedAccountId": "personal" }));
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    assert!(rt.state.session.chat.acp.book.own_account_chats.contains(CHAT), "the chat's next agent is keyed to it");

    // The idle chat closes its session on the old agent and stops it.
    let (_, close) = calls(&rt.state, WsRequestType::CloseSession).pop().expect("the session closes");
    assert_eq!(close, json!({ "agentId": "agent-1", "sessionId": CHAT }));
    assert_eq!(calls(&rt.state, WsRequestType::KillAgent).last().map(|(_, p)| p["agentId"].clone()), Some(json!("agent-1")));
    answer(&mut rt, WsRequestType::CloseSession, json!({}));

    // Then it reopens from its history and resumes on a fresh agent the host starts for the chat.
    let payload = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "agentConfigId": CLAUDE, "cwd": "/work", "projectId": "p-a",
            "title": "Chat", "status": "closed", "createdAt": 5, "lastSeq": 2 },
        "messages": [{ "id": "turn:1", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hi" }] }],
        "toolCalls": [],
        "switches": [],
    });
    for _ in 0..3 {
        if !calls(&rt.state, WsRequestType::SpawnAgent).is_empty() {
            break;
        }
        answer(&mut rt, WsRequestType::GetSessionPayloadTail, payload.clone());
    }
    assert!(calls(&rt.state, WsRequestType::ListAgents).is_empty(), "the agent it left may still list the chat, so the host is not asked for an owner");
    let (_, spawn) = calls(&rt.state, WsRequestType::SpawnAgent).pop().expect("the reopen starts a fresh agent");
    assert_eq!(spawn["config"]["configId"], CLAUDE);
    assert_eq!(spawn["sessionId"], CHAT, "the agent belongs to the chat, so the host starts it on the chat's Account");
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": { "loadSession": true }, "authMethods": [] }));
    let resumed = [WsRequestType::LoadSession, WsRequestType::ResumeSession]
        .into_iter()
        .find(|k| !calls(&rt.state, *k).is_empty())
        .expect("the chat resumes its session");
    answer(&mut rt, resumed, json!({}));
    settle(&mut rt);
    assert!(rt.state.session.composer.account_chips.restarts.is_empty(), "the restart finished");
}

/// The model panel's account and its list do all the toolbar chip did.
#[test]
fn the_model_panel_picks_and_manages_the_chats_account() {
    let mut rt = claude_chat();
    crate::tests::tap(&mut rt, CHIP);
    assert_eq!(chip_label(&rt, ACCOUNT).as_deref(), Some("Claude account: Personal, 5-hour 42% used. Change account"));
    crate::tests::tap(&mut rt, ACCOUNT);
    let work = format!("{ACCOUNT}-row-work");
    assert!(crate::tests::present(&rt, &work), "the accounts take the models' place");
    crate::tests::tap(&mut rt, &work);
    let (_, set) = calls(&rt.state, WsRequestType::SetChatClaudeAccount).pop().expect("the pick goes to the host");
    assert_eq!(set["accountId"], "work");
    assert!(!crate::tests::present(&rt, &work), "and the models come back");

    // Closing the panel leaves the list, so it opens on the models again.
    let mut rt = claude_chat();
    crate::tests::tap(&mut rt, CHIP);
    crate::tests::tap(&mut rt, ACCOUNT);
    let host = Host::Chat(CHAT.into());
    let open = |rt: &mut Runtime<State>, open: bool| rt.update(|s, tx| s.selector_act(&host, ui::composer::selector::SelectorAct::Open(open), tx));
    open(&mut rt, false);
    open(&mut rt, true);
    settle(&mut rt);
    assert!(crate::tests::present(&rt, ACCOUNT));
    crate::tests::tap(&mut rt, ACCOUNT);
    crate::tests::tap(&mut rt, &format!("{ACCOUNT}-manage"));
    assert!(rt.state.draft(&host).is_some_and(|d| !d.agent_open), "Manage accounts closes the panel");
    assert!(rt.state.session.composer.account_chips.open.is_none());
}

#[test]
fn a_busy_chat_moves_to_its_new_account_when_its_reply_ends() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let event = json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "blocks": [] }, 3] });
        s.acp_step(serde_json::from_value(event).expect("event"));
        s.account_chip_act(&Host::Chat(CHAT.into()), "claude", ui::composer::account_chip::AccountAct::Choose(Some("work".into())));
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    let toast: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toast.contains(&"This chat moves to Work when its reply ends".to_owned()), "{toast:?}");
    assert!(calls(&rt.state, WsRequestType::CloseSession).is_empty(), "the turn keeps running");
    rt.update_if(|s, _| {
        let event = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "end_turn" }, 4] });
        s.acp_step(serde_json::from_value(event).expect("event"));
        true
    });
    settle(&mut rt);
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 1, "the chat restarts once its turn ended");
}

#[test]
fn a_pick_another_client_beat_is_not_applied_and_restarts_nothing() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.account_chip_act(&Host::Chat(CHAT.into()), "claude", ui::composer::account_chip::AccountAct::Choose(Some("work".into())));
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": false }));
    assert!(calls(&rt.state, WsRequestType::CloseSession).is_empty());
    let toast: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toast.contains(&"The account of this chat already changed".to_owned()), "{toast:?}");
}

#[test]
fn the_launcher_picks_the_projects_account_and_restarts_its_open_chats() {
    let mut rt = claude_chat();
    let launcher = Host::Launcher("p-a".into());
    rt.update_if(|s, _| {
        s.session.composer.picked = Some(CLAUDE.into());
        s.draft_mut(&launcher);
        true
    });
    settle(&mut rt);
    let view = rt.state.account_view(&launcher).expect("an account");
    assert_eq!(view.heading, "Account for this project");
    assert_eq!((view.rows[0].title.as_str(), view.rows[0].detail.as_str()), ("Follow default", "Uses Personal"));
    rt.update_if(|s, _| {
        s.account_chip_act(&launcher, "claude", ui::composer::account_chip::AccountAct::Choose(Some("work".into())));
        true
    });
    settle(&mut rt);
    let (_, set) = calls(&rt.state, WsRequestType::SetProjectClaudeAccount).pop().expect("the project pick goes to the host");
    assert_eq!(set, json!({ "projectId": "p-a", "accountId": "work" }));
    answer(&mut rt, WsRequestType::SetProjectClaudeAccount, json!({ "applied": true }));
    let toast: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toast.contains(&"This project now uses Work".to_owned()), "{toast:?}");
    assert_eq!(
        calls(&rt.state, WsRequestType::CloseSession).last().map(|(_, p)| p["sessionId"].clone()),
        Some(json!(CHAT)),
        "the project's open chat restarts on the new account"
    );
}

#[test]
fn the_antigravity_chip_lists_each_accounts_tier() {
    let mut rt = claude_chat();
    let launcher = Host::Launcher("p-a".into());
    rt.update_if(|s, _| {
        s.session.composer.picked = Some(ANTIGRAVITY.into());
        s.draft_mut(&launcher);
        true
    });
    settle(&mut rt);
    answer(
        &mut rt,
        WsRequestType::ListAntigravityAccounts,
        json!({ "accounts": [{ "id": "g1", "name": "Google", "builtin": true, "signedIn": true }], "defaultAccountId": "g1",
            "projectAccounts": {}, "chatAccounts": {}, "autoSwitch": false }),
    );
    answer(
        &mut rt,
        WsRequestType::ListAntigravityUsage,
        json!({ "usage": [{ "accountId": "g1", "status": "ok", "planType": "Google AI Pro", "checkedAt": 0, "message": null,
            "windows": [{ "kind": "model", "label": "Gemini 3 Pro", "modelId": "g3", "percent": 40, "resetsAt": null }] }] }),
    );
    let view = rt.state.account_view(&launcher).expect("an account");
    assert_eq!(view.provider, "antigravity");
    assert_eq!(view.rows[1].detail, "Google AI Pro · Gemini 3 Pro 40%", "the tier and the most used model");
    assert_eq!(view.readings.iter().map(|r| (r.short.as_str(), r.percent)).collect::<Vec<_>>(), [("Gemini 3 Pro", 40)]);
}

/// The reopen of a restarted chat, answered until it resumes on `agent`.
pub(crate) fn reopen(rt: &mut Runtime<State>, agent: &str) {
    start_agent(rt, agent);
    let resumed = [WsRequestType::LoadSession, WsRequestType::ResumeSession]
        .into_iter()
        .rev()
        .find(|k| !calls(&rt.state, *k).is_empty())
        .expect("the chat resumes its session");
    answer(rt, resumed, json!({}));
    settle(rt);
}

/// The reopen of a restarted chat, answered until its new agent `agent` runs.
fn start_agent(rt: &mut Runtime<State>, agent: &str) {
    let payload = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "agentConfigId": CLAUDE, "cwd": "/work", "projectId": "p-a",
            "title": "Chat", "status": "closed", "createdAt": 5, "lastSeq": 2 },
        "messages": [{ "id": "turn:1", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hi" }] }],
        "toolCalls": [],
        "switches": [],
    });
    let spawns = calls(&rt.state, WsRequestType::SpawnAgent).len();
    for _ in 0..3 {
        if calls(&rt.state, WsRequestType::SpawnAgent).len() > spawns {
            break;
        }
        answer(rt, WsRequestType::GetSessionPayloadTail, payload.clone());
        if calls(&rt.state, WsRequestType::ListAgents).last().is_some_and(|(call, _)| rt.state.session.sync.pending.contains_key(call)) {
            answer(rt, WsRequestType::ListAgents, json!([]));
        }
    }
    assert!(calls(&rt.state, WsRequestType::SpawnAgent).len() > spawns, "the reopen starts a fresh agent");
    answer(rt, WsRequestType::SpawnAgent, json!({ "agentId": agent, "capabilities": { "loadSession": true }, "authMethods": [] }));
}

fn choose(rt: &mut Runtime<State>, host: &Host, account: &str) {
    rt.update_if(|s, _| {
        s.account_chip_act(host, "claude", ui::composer::account_chip::AccountAct::Choose(Some(account.into())));
        true
    });
    settle(rt);
}

fn switching(rt: &Runtime<State>, host: &Host) -> bool {
    rt.state.session.composer.account_chips.switching.contains(&(host.clone(), "claude"))
}

fn toasts(rt: &Runtime<State>) -> Vec<String> {
    rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

#[test]
fn the_chip_stays_disabled_until_the_restart_finished_and_refuses_a_second_pick() {
    let mut rt = claude_chat();
    let chat = Host::Chat(CHAT.into());
    choose(&mut rt, &chat, "work");
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 1, "the idle chat restarts");
    assert!(switching(&rt, &chat), "the account stays disabled through the restart");
    crate::tests::tap(&mut rt, CHIP);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some(ACCOUNT) && e.label.as_deref().is_some_and(|l| l.ends_with("Changing account"))));
    crate::tests::tap(&mut rt, ACCOUNT);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-account-list"))), "a press opens no list");

    // A second pick while the chat restarts is refused: the host never records it.
    choose(&mut rt, &chat, "personal");
    assert_eq!(calls(&rt.state, WsRequestType::SetChatClaudeAccount).len(), 1, "the second pick is refused");

    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    assert!(rt.state.session.composer.account_chips.restarts.is_empty(), "the restart finished");
    assert!(!switching(&rt, &chat), "the chip is free again");
    assert!(toasts(&rt).iter().any(|t| t.contains("Work")), "the toast names the account the host recorded: {:?}", toasts(&rt));
    assert!(!toasts(&rt).iter().any(|t| t.contains("Personal")), "{:?}", toasts(&rt));
}

#[test]
fn a_restart_asked_for_after_the_session_closed_runs_once_more() {
    let mut rt = claude_chat();
    let chat = Host::Chat(CHAT.into());
    choose(&mut rt, &chat, "work");
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    // The Project's Account changes while the chat reopens (from the launcher, say).
    rt.update_if(|s, _| {
        s.restart_chat(CHAT, None);
        true
    });
    reopen(&mut rt, "agent-2");
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 2, "the chat restarts again on what the host records now");
    assert!(switching(&rt, &chat), "the chip waits for the queued restart too");
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-3");
    assert!(rt.state.session.composer.account_chips.restarts.is_empty());
    assert!(!switching(&rt, &chat));
}

/// Another chat runs on agent-1, so that agent stays up when the first one leaves.
pub(crate) fn share_the_agent(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let sessions = &mut s.session.chat.acp.sessions;
        let mut other = sessions[CHAT].clone();
        other.id = "chat-2".into();
        sessions.insert(other.id.clone(), other);
        true
    });
}

/// A chat moving to Work: its session on agent-1 closes. Another chat runs on that agent.
fn closing_on_a_shared_agent() -> Runtime<State> {
    let mut rt = claude_chat();
    share_the_agent(&mut rt);
    choose(&mut rt, &Host::Chat(CHAT.into()), "work");
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    rt
}

/// The same chat once that session closed.
fn leaving_a_shared_agent() -> Runtime<State> {
    let mut rt = closing_on_a_shared_agent();
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    rt
}

/// The phone sends a prompt to agent-1 while the chat reopens on `agent`: the host refuses
/// `agent`, and the chat shows the phone's turn.
pub(crate) fn phone_goes_on(rt: &mut Runtime<State>, agent: &str) {
    start_agent(rt, agent);
    let (call, _) = calls(&rt.state, WsRequestType::LoadSession).pop().expect("the chat loads on the new agent");
    rt.update_if(|s, _| {
        let error = troupe_protocol::ws::WsError {
            code: "session_owned_by_other".into(),
            message: "ACP_SESSION_OWNED_BY_OTHER: session chat-1 is owned by live agent agent-1 with a turn in flight".into(),
            details: None,
        };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    settle(rt);
    let payload = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "agentConfigId": CLAUDE, "cwd": "/work", "projectId": "p-a",
            "title": "Chat", "status": "active", "createdAt": 5, "lastSeq": 3, "turnActive": true },
        "messages": [
            { "id": "turn:1", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hi" }] },
            { "id": "turn:3", "role": "user", "seq": 3, "timestamp": 2, "streaming": false, "blocks": [{ "type": "text", "text": "from the phone" }] },
        ],
        "toolCalls": [],
        "switches": [],
    });
    answer(rt, WsRequestType::GetSessionPayloadTail, payload);
    answer(rt, WsRequestType::ListAgents, json!([{ "id": "agent-1", "configId": CLAUDE, "ownsSession": [CHAT] }]));
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "agent-1", "the chat shows the phone's turn");
}

pub(crate) fn phone_turn_ends(rt: &mut Runtime<State>, turn: &str) {
    rt.update_if(|s, _| {
        let event = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "stopReason": "end_turn" }, 4] });
        s.acp_step(serde_json::from_value(event).expect("event"));
        true
    });
    settle(rt);
}

#[test]
fn a_chat_the_phone_keeps_on_its_old_agent_moves_after_that_turn() {
    let mut rt = leaving_a_shared_agent();
    let chat = Host::Chat(CHAT.into());
    let moved = "This chat now uses Work".to_owned();
    phone_goes_on(&mut rt, "agent-2");
    assert!(!toasts(&rt).contains(&moved), "it still runs the old account: {:?}", toasts(&rt));
    assert!(switching(&rt, &chat), "the move goes on");
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 1, "the phone's turn keeps running");

    phone_turn_ends(&mut rt, "phone-1");
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 2, "the chat leaves once the turn ended");
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-3");
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "agent-3");
    assert!(toasts(&rt).contains(&moved), "{:?}", toasts(&rt));
    assert!(!switching(&rt, &chat));
}

#[test]
fn a_chat_that_comes_back_on_its_old_agent_twice_did_not_move() {
    let mut rt = leaving_a_shared_agent();
    phone_goes_on(&mut rt, "agent-2");
    phone_turn_ends(&mut rt, "phone-1");
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    phone_goes_on(&mut rt, "agent-3");
    assert!(toasts(&rt).contains(&"Could not restart this chat on Work".to_owned()), "{:?}", toasts(&rt));
    assert!(!switching(&rt, &Host::Chat(CHAT.into())), "the account can be picked again");
    phone_turn_ends(&mut rt, "phone-2");
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 2, "it does not try for ever");
}

/// The host answers no close within its 20 s wait.
fn close_takes_too_long(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.now += 25.0;
        true
    });
    settle(rt);
}

#[test]
fn a_chat_that_closed_late_still_moves_after_the_phones_turn() {
    let mut rt = closing_on_a_shared_agent();
    close_takes_too_long(&mut rt);
    assert!(toasts(&rt).contains(&"Could not restart this chat on Work".to_owned()), "{:?}", toasts(&rt));
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    phone_goes_on(&mut rt, "agent-2");
    phone_turn_ends(&mut rt, "phone-1");
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 2, "the chat leaves once the turn ended");
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-3");
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "agent-3");
}

#[test]
fn a_late_close_on_the_second_try_gives_no_third_one() {
    let mut rt = leaving_a_shared_agent();
    phone_goes_on(&mut rt, "agent-2");
    phone_turn_ends(&mut rt, "phone-1");
    close_takes_too_long(&mut rt);
    assert!(toasts(&rt).contains(&"Could not restart this chat on Work".to_owned()), "{:?}", toasts(&rt));
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    phone_goes_on(&mut rt, "agent-3");
    phone_turn_ends(&mut rt, "phone-2");
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 2, "it does not try for ever");
}

#[test]
fn a_chat_leaves_the_phones_agent_before_that_agent_is_gone() {
    let mut rt = claude_chat();
    let launcher = Host::Launcher("p-a".into());
    rt.update_if(|s, _| {
        s.acp_step(model::acp::Event::CloseSession(CHAT.into()));
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    // The chat opens on the agent that the phone started.
    rt.update_if(|s, _| {
        s.reopen_chat(CHAT);
        s.session.composer.picked = Some(CLAUDE.into());
        s.draft_mut(&launcher);
        true
    });
    settle(&mut rt);
    let payload = json!({
        "metadata": { "id": CHAT, "agentId": "phone-agent", "agentConfigId": CLAUDE, "cwd": "/work", "projectId": "p-a",
            "title": "Chat", "status": "closed", "createdAt": 5, "lastSeq": 2 },
        "messages": [], "toolCalls": [], "switches": [],
    });
    answer(&mut rt, WsRequestType::GetSessionPayloadTail, payload);
    let owners = json!([{ "id": "phone-agent", "configId": CLAUDE, "ownsSession": [CHAT], "capabilities": { "loadSession": true } }]);
    answer(&mut rt, WsRequestType::ListAgents, owners);
    answer(&mut rt, WsRequestType::LoadSession, json!({}));
    settle(&mut rt);
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "phone-agent");

    choose(&mut rt, &launcher, "work");
    answer(&mut rt, WsRequestType::SetProjectClaudeAccount, json!({ "applied": true }));
    assert_eq!(calls(&rt.state, WsRequestType::KillAgent).last().map(|(_, p)| p["agentId"].clone()), Some(json!("phone-agent")));
    // The host closed the chat, but has not said yet that the agent is gone.
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "agent-2");
}

#[test]
fn a_double_click_sends_one_pick() {
    let mut rt = claude_chat();
    let chat = Host::Chat(CHAT.into());
    choose(&mut rt, &chat, "work");
    choose(&mut rt, &chat, "work");
    assert_eq!(calls(&rt.state, WsRequestType::SetChatClaudeAccount).len(), 1, "the chip is disabled while its pick is in flight");
    assert!(switching(&rt, &chat));
}

#[test]
fn a_failed_pick_frees_the_chip_and_restarts_nothing() {
    let mut rt = claude_chat();
    let chat = Host::Chat(CHAT.into());
    choose(&mut rt, &chat, "work");
    let (call, _) = calls(&rt.state, WsRequestType::SetChatClaudeAccount).pop().expect("the pick goes out");
    rt.update_if(|s, _| {
        let error = troupe_protocol::ws::WsError { code: "internal".into(), message: "disk full".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    settle(&mut rt);
    assert!(!switching(&rt, &chat), "the chip is free again");
    assert!(calls(&rt.state, WsRequestType::CloseSession).is_empty(), "nothing restarts");
    assert!(rt.state.session.composer.account_chips.restarts.is_empty());
    assert!(toasts(&rt).contains(&"Could not switch the account".to_owned()), "{:?}", toasts(&rt));
    assert!(!rt.state.session.chat.acp.book.own_account_chats.contains(CHAT));
}

#[test]
fn a_project_pick_prepares_warm_sessions_again_but_leaves_ones_with_an_mcp_set() {
    let mut rt = claude_chat();
    let launcher = Host::Launcher("p-a".into());
    let plain = format!("{CLAUDE}\0/work");
    let with_mcp = format!("{CLAUDE}\0/work\0mcp-1");
    rt.update_if(|s, _| {
        s.session.chat.acp.prepared_sessions.insert(plain.clone(), CHAT.into());
        s.session.chat.acp.prepared_sessions.insert(with_mcp.clone(), CHAT.into());
        s.session.composer.picked = Some(CLAUDE.into());
        s.draft_mut(&launcher);
        true
    });
    settle(&mut rt);
    choose(&mut rt, &launcher, "work");
    answer(&mut rt, WsRequestType::SetProjectClaudeAccount, json!({ "applied": true }));
    assert_eq!(rt.state.session.chat.acp.prepared_sessions.get(&with_mcp).map(String::as_str), Some(CHAT), "the MCP warm session stays");
    assert_ne!(rt.state.session.chat.acp.prepared_sessions.get(&plain).map(String::as_str), Some(CHAT), "the plain one is prepared again");
}

#[test]
fn a_chat_reopening_from_history_when_the_project_account_changes_restarts_once_open() {
    let mut rt = claude_chat();
    let launcher = Host::Launcher("p-a".into());
    // The chat closed and opens again from its history on an agent of the old Account.
    rt.update_if(|s, _| {
        s.acp_step(model::acp::Event::CloseSession(CHAT.into()));
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    rt.update_if(|s, _| {
        s.reopen_chat(CHAT);
        s.session.composer.picked = Some(CLAUDE.into());
        s.draft_mut(&launcher);
        true
    });
    settle(&mut rt);
    let payload = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "agentConfigId": CLAUDE, "cwd": "/work", "projectId": "p-a",
            "title": "Chat", "status": "closed", "createdAt": 5, "lastSeq": 2 },
        "messages": [], "toolCalls": [], "switches": [],
    });
    for _ in 0..3 {
        if !calls(&rt.state, WsRequestType::SpawnAgent).is_empty() {
            break;
        }
        answer(&mut rt, WsRequestType::GetSessionPayloadTail, payload.clone());
        if calls(&rt.state, WsRequestType::ListAgents).last().is_some_and(|(call, _)| rt.state.session.sync.pending.contains_key(call)) {
            answer(&mut rt, WsRequestType::ListAgents, json!([]));
        }
    }
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": { "loadSession": true }, "authMethods": [] }));
    assert!(rt.state.session.chat.acp.history_opening(CHAT), "the chat is still opening");
    let closes = calls(&rt.state, WsRequestType::CloseSession).len();

    choose(&mut rt, &launcher, "work");
    answer(&mut rt, WsRequestType::SetProjectClaudeAccount, json!({ "applied": true }));
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), closes, "nothing restarts while the chat opens");
    assert!(rt.state.session.composer.account_chips.restarts.contains_key(CHAT), "the chat waits to restart");

    let resumed = [WsRequestType::LoadSession, WsRequestType::ResumeSession]
        .into_iter()
        .find(|k| !calls(&rt.state, *k).is_empty())
        .expect("the chat resumes its session");
    answer(&mut rt, resumed, json!({}));
    settle(&mut rt);
    assert_eq!(
        calls(&rt.state, WsRequestType::CloseSession).len(),
        closes + 1,
        "once open on the old Account's agent, the chat restarts"
    );
}

#[test]
fn a_chat_and_its_launcher_holding_one_restart_are_both_freed_when_it_finishes() {
    let mut rt = claude_chat();
    let chat = Host::Chat(CHAT.into());
    let launcher = Host::Launcher("p-a".into());
    rt.update_if(|s, _| {
        s.session.composer.picked = Some(CLAUDE.into());
        s.draft_mut(&launcher);
        true
    });
    settle(&mut rt);
    // The chat runs Work of its own.
    rt.update_if(|s, _| {
        s.accounts_reload(model::settings::accounts::Provider::Claude);
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({ CHAT: "work" }), json!({})));
    assert!(rt.state.session.composer.account_chips.restarts.is_empty(), "its agent was not the model's: no restart");
    // The chat goes back to following its Project while the launcher picks the Project's.
    rt.update_if(|s, _| {
        s.account_chip_act(&chat, "claude", ui::composer::account_chip::AccountAct::Choose(None));
        true
    });
    settle(&mut rt);
    choose(&mut rt, &launcher, "work");
    let (chat_call, _) = calls(&rt.state, WsRequestType::SetChatClaudeAccount).pop().expect("the chat pick goes out");
    let (project_call, _) = calls(&rt.state, WsRequestType::SetProjectClaudeAccount).pop().expect("the project pick goes out");
    // Both replies land in one pump.
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call: chat_call, result: Ok(Some(json!({ "applied": true }))) });
        s.apply(Output::Reply { call: project_call, result: Ok(Some(json!({ "applied": true }))) });
        true
    });
    settle(&mut rt);
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 1, "one restart, not two");
    assert!(switching(&rt, &chat) && switching(&rt, &launcher), "both chips wait for it");
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    assert!(rt.state.session.composer.account_chips.restarts.is_empty());
    assert!(!switching(&rt, &chat), "the chat chip is free");
    assert!(!switching(&rt, &launcher), "the launcher chip is free");
}

#[test]
fn a_close_that_outlives_the_restart_frees_the_chip_and_still_reopens_the_chat() {
    let mut rt = claude_chat();
    let chat = Host::Chat(CHAT.into());
    choose(&mut rt, &chat, "work");
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 1);
    // The close outlives its 20 s wait.
    rt.update_if(|s, _| {
        s.now += 25.0;
        true
    });
    settle(&mut rt);
    assert!(!switching(&rt, &chat), "the chip is free once the restart stops waiting");
    let payloads = calls(&rt.state, WsRequestType::GetSessionPayloadTail).len();
    // The close lands late: the chat is not left closed, it reopens.
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    assert!(calls(&rt.state, WsRequestType::GetSessionPayloadTail).len() > payloads, "the closed chat opens again from its history");
    reopen(&mut rt, "agent-2");
    assert!(rt.state.session.composer.account_chips.restarts.is_empty());
}

#[test]
fn a_chat_found_to_own_an_account_after_it_opened_on_the_projects_agent_restarts() {
    let mut rt = claude_chat();
    // The chat reopens (as on a cold start) before the list says it runs its own Account.
    rt.update_if(|s, _| {
        s.acp_step(model::acp::Event::CloseSession(CHAT.into()));
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    rt.update_if(|s, _| {
        s.reopen_chat(CHAT);
        true
    });
    settle(&mut rt);
    reopen(&mut rt, "agent-2");
    let (_, spawn) = calls(&rt.state, WsRequestType::SpawnAgent).pop().expect("spawned");
    assert!(spawn.get("sessionId").is_none_or(Value::is_null), "the agent is the project's");
    let closes = calls(&rt.state, WsRequestType::CloseSession).len();

    rt.update_if(|s, _| {
        s.accounts_reload(model::settings::accounts::Provider::Claude);
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({ CHAT: "work" }), json!({})));
    assert!(rt.state.session.chat.acp.book.own_account_chats.contains(CHAT));
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), closes + 1, "the chat restarts onto an agent keyed to it");
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-3");
    let (_, spawn) = calls(&rt.state, WsRequestType::SpawnAgent).pop().expect("spawned");
    assert_eq!(spawn["sessionId"], CHAT);
    assert!(rt.state.session.composer.account_chips.restarts.is_empty());

    // A later read with the same answer restarts nothing.
    rt.update_if(|s, _| {
        s.accounts_reload(model::settings::accounts::Provider::Claude);
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({ CHAT: "work" }), json!({})));
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), closes + 1, "no second restart");
}

#[test]
fn an_older_account_list_does_not_undo_a_chat_pick_the_host_applied() {
    let mut rt = claude_chat();
    // A list read goes out before the pick and answers after it.
    rt.update_if(|s, _| {
        s.accounts_reload(model::settings::accounts::Provider::Claude);
        true
    });
    let (older, _) = calls(&rt.state, WsRequestType::ListClaudeAccounts).pop().expect("a list read");
    pick_work(&mut rt);
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    assert!(rt.state.session.chat.acp.book.own_account_chats.contains(CHAT));
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call: older, result: Ok(Some(claude_snapshot(json!({}), json!({})))) });
        true
    });
    settle(&mut rt);
    assert!(rt.state.session.chat.acp.book.own_account_chats.contains(CHAT), "the older list keeps the applied pick");
    let snapshot = rt.state.account_group(model::settings::accounts::Provider::Claude).snapshot.clone().expect("a snapshot");
    assert_eq!(snapshot["chatAccounts"][CHAT], json!("work"));
    // A list asked for after the ack is the host's word.
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({}), json!({})));
    assert!(!rt.state.session.chat.acp.book.own_account_chats.contains(CHAT), "a newer list wins");
}

/// The project window's Accounts page saves Work for p-a; the host answers `reply`.
fn save_project_account(reply: Value) -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.open_project_settings(Some("p-a"), Some("provider"));
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({}), json!({})));
    rt.update_if(|s, _| {
        s.project_account_choose(model::settings::accounts::Provider::Claude, Some("work".into()));
        s.save_project_accounts("p-a");
        true
    });
    settle(&mut rt);
    let (_, set) = calls(&rt.state, WsRequestType::SetProjectClaudeAccount).pop().expect("the save goes to the host");
    assert_eq!(set, json!({ "projectId": "p-a", "accountId": "work" }));
    answer(&mut rt, WsRequestType::SetProjectClaudeAccount, reply);
    rt
}

#[test]
fn a_project_settings_save_restarts_the_projects_open_chats() {
    let rt = save_project_account(json!({ "applied": true }));
    assert_eq!(
        calls(&rt.state, WsRequestType::CloseSession).last().map(|(_, p)| p["sessionId"].clone()),
        Some(json!(CHAT)),
        "the project's open chat restarts on the new account"
    );
}

#[test]
fn a_project_settings_save_the_host_did_not_apply_restarts_nothing() {
    let rt = save_project_account(json!({ "applied": false }));
    assert!(calls(&rt.state, WsRequestType::CloseSession).is_empty(), "nothing restarts");
}
