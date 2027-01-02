//! The usage-limit docks, the context card's Compact and the Background rail at work: a
//! near-limit warning and its dismiss, the at-limit notice that switches and continues with
//! the switch notice, continuing when the window resets, the host's own switch the chat
//! follows, `/compact` from the desktop ring, and the commands the agent left running.

use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::composer_accounts_tests::{answer, calls, claude_chat, claude_snapshot, reopen, settle};
use crate::tests::{present, tap};

const CHAT: &str = "chat-1";
const DOCK: &str = "limit-claude-chat-1";

fn set_limit(rt: &mut Runtime<State>, limit: Value) {
    rt.update_if(|s, _| {
        let usage = json!({ "used": 50000, "size": 200000, "baselineUsed": 0, "updatedAt": 1.0, "source": "acp", "rateLimit": limit });
        s.session.chat.acp.session_usage.insert(CHAT.into(), serde_json::from_value(usage).expect("usage"));
        true
    });
    settle(rt);
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    texts(rt).iter().any(|t| t.contains(words))
}

fn deliver(rt: &mut Runtime<State>, kind: WsEventType, seq: u64, payload: Value) {
    rt.update_if(|s, _| {
        s.apply(Output::Event(WsEvent { sid: Some(CHAT.into()), seq, kind, payload: payload.clone() }));
        true
    });
    settle(rt);
}

#[test]
fn a_chat_near_its_limit_warns_until_dismissed() {
    let mut rt = claude_chat();
    set_limit(&mut rt, json!({ "status": "allowed_warning", "percent": 84.4, "kind": "five_hour", "resetsAt": null }));
    assert!(present(&rt, DOCK), "the warning docks on the composer");
    assert!(shows(&rt, "Personal has used 84% of its 5-hour limit."));
    assert!(present(&rt, &format!("{DOCK}-menu")), "Claude offers its other Accounts in a menu");
    tap(&mut rt, &format!("{DOCK}-dismiss"));
    settle(&mut rt);
    assert!(!present(&rt, DOCK), "Dismiss hides it for this window");
    set_limit(&mut rt, json!({ "status": "allowed_warning", "percent": 90, "kind": "five_hour", "resetsAt": 4_000_000_000.0 }));
    assert!(present(&rt, DOCK), "a new window shows it again");
}

#[test]
fn at_the_limit_the_chat_switches_and_continues_with_the_switch_notice() {
    let mut rt = claude_chat();
    set_limit(&mut rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": null }));
    assert!(present(&rt, DOCK));
    assert!(shows(&rt, "Personal reached its 5-hour limit."));
    assert!(shows(&rt, "It resets soon. Your draft is kept."));
    assert!(shows(&rt, "Go on with"));
    tap(&mut rt, &format!("{DOCK}-switch"));
    let (_, set) = calls(&rt.state, WsRequestType::SetChatClaudeAccount).pop().expect("the switch goes to the host");
    assert_eq!(set, json!({ "projectId": "p-a", "sessionId": CHAT, "accountId": "work", "expectedAccountId": "personal" }));
    settle(&mut rt);
    assert!(shows(&rt, "Switching to Work and continuing…"));
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    let prompts = calls(&rt.state, WsRequestType::SendPrompt);
    let text = prompts.last().map(|(_, p)| p["content"][0]["text"].clone()).expect("the chat continues with a prompt");
    assert_eq!(
        text,
        json!("You moved this chat from Claude account Personal to Work because Personal reached its 5-hour limit. Continue the task you were working on. Subagents and background commands that were running before the switch were stopped; restart the ones that are still needed.")
    );
    assert!(
        rt.state.session.chat.acp.session_usage.get(CHAT).and_then(|usage| usage.rate_limit.as_ref()).is_none(),
        "the limit clears once the chat runs again"
    );
    assert!(rt.state.session.composer.limits.switching.is_empty());
    assert!(!present(&rt, DOCK));
}

#[test]
fn with_no_other_account_the_chat_continues_when_the_window_resets() {
    let mut rt = claude_chat();
    let mut snapshot = claude_snapshot(json!({}), json!({}));
    snapshot["accounts"][1]["signedIn"] = json!(false);
    rt.update_if(|s, _| {
        s.account_group_mut(model::settings::accounts::Provider::Claude).snapshot = Some(snapshot.clone());
        true
    });
    set_limit(&mut rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": 2_000_000_000.0 }));
    assert!(shows(&rt, "No other account has room left right now."));
    tap(&mut rt, &format!("{DOCK}-resume"));
    let (_, set) = calls(&rt.state, WsRequestType::SetClaudeResume).pop().expect("the continue goes to the host");
    assert!(set["at"].is_u64(), "the host reads whole epoch ms: {set}");
    assert_eq!(set, json!({ "sessionId": CHAT, "at": 2_000_000_000_000_u64 }));
    answer(&mut rt, WsRequestType::SetClaudeResume, json!({}));
    deliver(&mut rt, WsEventType::ClaudeLimitAction, 1, json!({ "sessionId": CHAT, "projectId": "p-a", "action": "resume_scheduled", "at": 2_000_000_000_000.0 }));
    assert!(shows(&rt, "Continues at"), "the dock says when the chat continues");
    assert!(!present(&rt, &format!("{DOCK}-resume")));
    tap(&mut rt, &format!("{DOCK}-cancel-resume"));
    let (_, cancel) = calls(&rt.state, WsRequestType::SetClaudeResume).pop().expect("cancel");
    assert_eq!(cancel, json!({ "sessionId": CHAT, "at": null }));
    deliver(&mut rt, WsEventType::ClaudeLimitAction, 2, json!({ "sessionId": CHAT, "projectId": "p-a", "action": "failed", "reason": "no account" }));
    deliver(&mut rt, WsEventType::ClaudeLimitAction, 2, json!({ "sessionId": CHAT, "projectId": "p-a", "action": "failed", "reason": "no account" }));
    let failures = rt.state.toasts.visible().iter().filter(|t| t.title == "Troupe could not continue the chat").count();
    assert_eq!(failures, 1, "a replayed failure toasts once");
}

#[test]
fn a_chat_the_host_moved_follows_its_new_agent_once_it_connects() {
    let mut rt = claude_chat();
    set_limit(&mut rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": null }));
    let switched = json!({ "sessionId": CHAT, "projectId": "p-a", "action": "switched",
        "from": { "id": "personal", "name": "Personal" }, "to": { "id": "work", "name": "Work" }, "fromAgentId": "agent-1", "newAgentId": "agent-9" });
    deliver(&mut rt, WsEventType::ClaudeLimitAction, 3, switched);
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "agent-1", "the new agent has not connected here yet");
    rt.update_if(|s, _| {
        s.session.chat.acp.agent_status.insert("agent-9".into(), json!("connected"));
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "agent-9");
    assert_eq!(rt.state.session.chat.acp.session_usage[CHAT].rate_limit, None);
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Personal reached its limit. Continued on Work."));
}

#[test]
fn the_desktop_context_card_compacts_once() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.session.chat.acp.commands.insert(CHAT.into(), vec![json!({ "name": "compact", "description": "Compact the context" })]);
        let wrote = json!({ "id": "u-1", "role": "user", "blocks": [{ "type": "text", "text": "hi" }], "streaming": false, "timestamp": 0 });
        s.session.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(wrote).expect("message"));
        true
    });
    set_limit(&mut rt, Value::Null);
    tap(&mut rt, "composer-chat-chat-1-context");
    assert!(present(&rt, "composer-chat-chat-1-compact"), "the card offers Compact when the agent lists /compact");
    tap(&mut rt, "composer-chat-chat-1-compact");
    let prompts = calls(&rt.state, WsRequestType::SendPrompt);
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].1["content"], json!([{ "type": "text", "text": "/compact" }]));
    tap(&mut rt, "composer-chat-chat-1-compact");
    assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), 1, "a pending request sends nothing more");
    assert!(shows(&rt, "Compacting…"));
}

#[test]
fn the_agents_tray_lists_the_commands_the_agent_left_running() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        // A chat with a turn behind it, not the start screen (which has no tray).
        let wrote = json!({ "id": "u-1", "role": "user", "blocks": [{ "type": "text", "text": "hi" }], "streaming": false, "timestamp": 0 });
        s.session.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(wrote).expect("message"));
        let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
        session.background_commands = Some(json!({ "agentId": "agent-1", "revision": 1, "commands": [
            { "toolCallId": "tc-1", "title": "Dev server", "command": "bun dev", "startedAtMs": 0, "state": "running" },
            { "toolCallId": "tc-2", "title": "", "command": "cargo test", "startedAtMs": 0, "endedAtMs": 65_000, "state": "ended" },
        ] }));
        true
    });
    for _ in 0..3 {
        settle(&mut rt);
    }
    let key = "agents-tray-chat-1";
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("{key}-toggle"))).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("1 command running"));
    tap(&mut rt, &format!("{key}-toggle"));
    settle(&mut rt);
    assert!(present(&rt, "agents-tray-command-tc-1"));
    assert!(shows(&rt, "The agent gets each result when the command ends."));
    assert!(shows(&rt, "1m 05s"), "an ended command shows how long it ran");
    tap(&mut rt, "agents-tray-command-tc-2");
    assert!(!rt.state.session.chat.reader.is_tray_open(CHAT), "a row collapses the tray");
}

/// The host's switch reaches this chat and its new agent connects, before the list read
/// asked for with the switch has arrived.
fn host_switch_followed(rt: &mut Runtime<State>) {
    set_limit(rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": null }));
    let switched = json!({ "sessionId": CHAT, "projectId": "p-a", "action": "switched",
        "from": { "id": "personal", "name": "Personal" }, "to": { "id": "work", "name": "Work" }, "fromAgentId": "agent-1", "newAgentId": "agent-9" });
    deliver(rt, WsEventType::ClaudeLimitAction, 3, switched);
    rt.update_if(|s, _| {
        s.session.chat.acp.agent_status.insert("agent-9".into(), json!("connected"));
        true
    });
    settle(rt);
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "agent-9", "the chat points at the new agent at once");
}

/// Reuse keys held by `agent`: (the chat's own, the Project's).
fn keys_of(s: &State, agent: &str) -> (usize, usize) {
    let held: Vec<&String> = s.session.chat.acp.config_to_live_agent.iter().filter(|(_, v)| v.as_str() == Some(agent)).map(|(k, _)| k).collect();
    let own = held.iter().filter(|k| k.contains("\0chat\0")).count();
    (own, held.len() - own)
}

#[test]
fn a_host_switch_onto_the_chats_own_account_keys_the_new_agent_to_the_chat_once_the_list_arrives() {
    let mut rt = claude_chat();
    host_switch_followed(&mut rt);
    assert_eq!(keys_of(&rt.state, "agent-9"), (0, 0), "nothing is keyed on the stale list");
    let closes = calls(&rt.state, WsRequestType::CloseSession).len();
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({ CHAT: "work" }), json!({})));
    assert_eq!(keys_of(&rt.state, "agent-9"), (1, 0), "the chat's own key, never the Project's");
    assert!(rt.state.session.chat.acp.book.own_account_chats.contains(CHAT));
    settle(&mut rt);
    assert!(rt.state.session.composer.account_chips.restarts.is_empty(), "the own-account sync finds the agent keyed to the chat");
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), closes, "the chat (and its background commands) keeps running");
}

#[test]
fn a_host_switch_of_a_chat_following_its_project_keys_the_projects_agent() {
    let mut rt = claude_chat();
    host_switch_followed(&mut rt);
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({}), json!({ "p-a": "work" })));
    assert_eq!(keys_of(&rt.state, "agent-9"), (0, 1), "the Project's key");
}

#[test]
fn a_list_that_arrived_before_the_agent_connected_keys_it_on_the_follow() {
    let mut rt = claude_chat();
    set_limit(&mut rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": null }));
    let switched = json!({ "sessionId": CHAT, "projectId": "p-a", "action": "switched",
        "from": { "id": "personal", "name": "Personal" }, "to": { "id": "work", "name": "Work" }, "fromAgentId": "agent-1", "newAgentId": "agent-9" });
    deliver(&mut rt, WsEventType::ClaudeLimitAction, 3, switched);
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({ CHAT: "work" }), json!({})));
    rt.update_if(|s, _| {
        s.session.chat.acp.agent_status.insert("agent-9".into(), json!("connected"));
        true
    });
    settle(&mut rt);
    assert_eq!(keys_of(&rt.state, "agent-9"), (1, 0));
}

#[test]
fn the_switch_button_uses_the_account_it_was_drawn_with() {
    let mut rt = claude_chat();
    set_limit(&mut rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": null }));
    rt.update_if(|s, _| {
        s.limit_act(CHAT, ui::composer::limit_dock::LimitAct::Switch("gone".into()));
        true
    });
    assert!(calls(&rt.state, WsRequestType::SetChatClaudeAccount).is_empty(), "an Account no longer offered is not switched to");
    rt.update_if(|s, _| {
        s.limit_act(CHAT, ui::composer::limit_dock::LimitAct::Switch("work".into()));
        true
    });
    let (_, set) = calls(&rt.state, WsRequestType::SetChatClaudeAccount).pop().expect("the switch");
    assert_eq!(set["accountId"], json!("work"));
}

#[test]
fn a_switch_notice_the_host_refuses_warns_that_it_was_not_sent() {
    let mut rt = claude_chat();
    set_limit(&mut rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": null }));
    tap(&mut rt, &format!("{DOCK}-switch"));
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    let (call, _) = calls(&rt.state, WsRequestType::SendPrompt).pop().expect("the notice");
    rt.update_if(|s, _| {
        let error = troupe_protocol::ws::WsError { code: "internal".into(), message: "nope".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    settle(&mut rt);
    let warned = rt.state.toasts.visible().iter().any(|t| {
        t.title == "The chat moved to the new account"
            && t.description.as_deref() == Some("The message asking it to continue was not sent. Send a message to continue.")
    });
    assert!(warned);
}

#[test]
fn a_restart_that_gives_up_on_a_late_close_sends_no_notice_when_it_reopens() {
    let mut rt = claude_chat();
    set_limit(&mut rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": null }));
    tap(&mut rt, &format!("{DOCK}-switch"));
    answer(&mut rt, WsRequestType::SetChatClaudeAccount, json!({ "applied": true }));
    rt.update_if(|s, _| {
        s.now += 25.0;
        true
    });
    settle(&mut rt);
    let late = rt.state.session.composer.account_chips.restarts.get(CHAT).expect("the late close");
    assert_eq!(late.notice, None, "the switch counted as failed");
    let prompts = calls(&rt.state, WsRequestType::SendPrompt).len();
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), prompts);
}

/// The Claude chat run as an Antigravity chat at its limit, with a continue scheduled.
fn antigravity_at_limit_with_a_continue() -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.session.composer.namespaces.insert(CHAT.into(), "config:acp-registry:antigravity-acp".into());
        s.account_group_mut(model::settings::accounts::Provider::Antigravity).snapshot = Some(claude_snapshot(json!({}), json!({})));
        s.session.composer.limits.resume.insert(CHAT.into(), crate::limits::Resume { at: 2_000_000_000_000.0, turn: None });
        true
    });
    set_limit(&mut rt, json!({ "status": "rejected", "kind": "five_hour", "resetsAt": 2_000_000_000.0 }));
    assert!(present(&rt, "limit-antigravity-chat-1"), "the Antigravity notice docks");
    tap(&mut rt, "limit-antigravity-chat-1-switch");
    assert!(calls(&rt.state, WsRequestType::SetChatAntigravityAccount).len() == 1, "the switch goes to the host");
    assert!(rt.state.session.composer.limits.resume.is_empty(), "the continue is set aside while the switch runs");
    rt
}

#[test]
fn a_failed_antigravity_switch_keeps_the_hosts_continue() {
    let mut rt = antigravity_at_limit_with_a_continue();
    let (call, _) = calls(&rt.state, WsRequestType::SetChatAntigravityAccount).pop().expect("the switch");
    rt.update_if(|s, _| {
        let error = troupe_protocol::ws::WsError { code: "internal".into(), message: "nope".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    settle(&mut rt);
    assert!(calls(&rt.state, WsRequestType::SetAntigravityResume).is_empty(), "the host's continue is not cancelled");
    assert_eq!(rt.state.session.composer.limits.resume.get(CHAT).map(|r| r.at), Some(2_000_000_000_000.0), "the saved time shows again");
}

#[test]
fn an_antigravity_switch_that_restarted_the_chat_cancels_the_hosts_continue() {
    let mut rt = antigravity_at_limit_with_a_continue();
    answer(&mut rt, WsRequestType::SetChatAntigravityAccount, json!({ "applied": true }));
    assert!(calls(&rt.state, WsRequestType::SetAntigravityResume).is_empty(), "not before the restart ran");
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    reopen(&mut rt, "agent-2");
    let (_, cancel) = calls(&rt.state, WsRequestType::SetAntigravityResume).pop().expect("the cancel");
    assert_eq!(cancel, json!({ "sessionId": CHAT, "at": null }));
    assert!(rt.state.session.composer.limits.resume.is_empty());
}

/// The app's poll once per `step` seconds.
fn wait(rt: &mut Runtime<State>, step: f64, times: usize, visible: bool) {
    for _ in 0..times {
        rt.update_if(|s, _| {
            s.now += step;
            s.accounts_tick(s.now, visible);
            true
        });
        settle(rt);
    }
}

#[test]
fn an_open_chat_reads_its_usage_every_five_minutes_while_the_window_shows() {
    let mut rt = claude_chat();
    let reads = |rt: &Runtime<State>| calls(&rt.state, WsRequestType::ListClaudeUsage).len();
    let first = reads(&rt);
    wait(&mut rt, 301.0, 4, true);
    assert_eq!(reads(&rt), first + 4);
    assert!(calls(&rt.state, WsRequestType::ListCodexUsage).is_empty(), "only the provider of the chat");
    wait(&mut rt, 301.0, 4, false);
    assert_eq!(reads(&rt), first + 4, "a hidden window reads nothing");
    wait(&mut rt, 1.0, 1, true);
    assert_eq!(reads(&rt), first + 5, "and catches up when it shows again");
}

#[test]
fn a_failed_first_account_read_is_tried_again_with_a_growing_wait() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.account_group_mut(model::settings::accounts::Provider::Claude).snapshot = None;
        s.session.composer.account_chips = Default::default();
        true
    });
    settle(&mut rt);
    let lists = |rt: &Runtime<State>| calls(&rt.state, WsRequestType::ListClaudeAccounts);
    for pause in [5.0, 10.0] {
        let (call, _) = lists(&rt).pop().expect("a list read");
        let sent = lists(&rt).len();
        rt.update_if(|s, _| {
            let error = troupe_protocol::ws::WsError { code: "INTERNAL".into(), message: "x".into(), details: None };
            s.apply(Output::Reply { call, result: Err(error) });
            true
        });
        wait(&mut rt, pause - 2.0, 1, true);
        assert_eq!(lists(&rt).len(), sent, "not yet after {pause} s");
        wait(&mut rt, 3.0, 1, true);
        assert_eq!(lists(&rt).len(), sent + 1, "again after {pause} s");
    }
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({}), json!({})));
    let sent = lists(&rt).len();
    wait(&mut rt, 400.0, 2, true);
    assert_eq!(lists(&rt).len(), sent);
}

#[test]
fn a_limit_goes_once_its_window_has_reset() {
    let mut rt = claude_chat();
    let resets = |rt: &mut Runtime<State>, in_s: f64| {
        rt.update_if(|s, _| {
            let usage = json!({ "used": 5, "size": 10, "baselineUsed": 0, "updatedAt": 1.0, "source": "acp",
                "rateLimit": { "status": "rejected", "kind": "five_hour", "resetsAt": crate::ids::now_ms() / 1000.0 + in_s } });
            s.session.chat.acp.session_usage.insert(CHAT.into(), serde_json::from_value(usage).expect("usage"));
            true
        });
    };
    resets(&mut rt, 3600.0);
    rt.update_if(|s, _| {
        let (passed, wake) = s.limits_tick(s.now);
        assert!(!passed && wake.is_some_and(|at| at > s.now + 3000.0 && at <= s.now + 3600.0), "it wakes at the reset: {wake:?}");
        true
    });
    settle(&mut rt);
    assert!(present(&rt, DOCK));
    resets(&mut rt, -1.0);
    rt.update_if(|s, _| {
        assert!(s.limits_tick(s.now).0, "and asks for a redraw");
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, DOCK), "{:?}", texts(&rt));
    assert!(rt.state.session.chat.acp.session_usage[CHAT].rate_limit.is_none());
}

/// #3590.
#[test]
fn a_continue_the_host_dropped_during_a_switch_does_not_come_back() {
    let mut rt = claude_chat();
    let codex = model::settings::accounts::Provider::Codex;
    let set_aside = |s: &mut State| {
        s.session.composer.limits.saved.insert(CHAT.into(), (codex, Some(super::limits::Resume { at: 5.0, turn: None })));
    };
    rt.update_if(|s, _| {
        set_aside(s);
        s.limit_switch_settled(CHAT, false);
        assert!(s.session.composer.limits.resume.remove(CHAT).is_some(), "the host still holds it");
        set_aside(s);
        true
    });
    deliver(&mut rt, WsEventType::CodexLimitAction, 9, json!({ "sessionId": CHAT, "projectId": "p-a", "action": "resume_cancelled" }));
    rt.update_if(|s, _| {
        s.limit_switch_settled(CHAT, false);
        true
    });
    assert!(rt.state.session.composer.limits.resume.is_empty());
}

const AGY_DOCK: &str = "limit-antigravity-chat-1";
const AGY_ERROR: &str = "chat-error-chat-1";

/// The chat run on Antigravity, with this account list.
fn antigravity_chat(snapshot: Value) -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let config = "acp-registry:antigravity-acp";
        s.session.composer.namespaces.insert(CHAT.into(), format!("config:{config}"));
        let keys = &mut s.session.chat.acp.config_to_live_agent;
        keys.clear();
        keys.insert(config.into(), json!("agent-1"));
        s.account_group_mut(model::settings::accounts::Provider::Antigravity).snapshot = Some(snapshot.clone());
        true
    });
    settle(&mut rt);
    rt
}

fn lone_snapshot() -> Value {
    let mut snapshot = claude_snapshot(json!({}), json!({}));
    snapshot["accounts"].as_array_mut().expect("accounts").truncate(1);
    snapshot
}

/// Sends a prompt and ends its turn with the host's `agent_error`.
fn fail_turn(rt: &mut Runtime<State>, message: &str, data: Value) {
    rt.update_if(|s, _| {
        s.acp_step(model::acp::Event::SendPrompt(CHAT.into(), "go on".into()));
        true
    });
    settle(rt);
    answer(rt, WsRequestType::SendPrompt, json!({}));
    rt.update_if(|s, _| {
        let event = json!({ "agentId": "agent-1", "sessionId": CHAT, "message": message, "code": -32603, "data": data });
        s.acp_step(model::acp::Event::AgentError(serde_json::from_value(event).expect("an error")));
        let end = json!({ "agentId": "agent-1", "sessionId": CHAT, "stopReason": "error" });
        s.acp_step(model::acp::Event::PromptComplete(serde_json::from_value(end).expect("an end"), None));
        true
    });
    settle(rt);
}

fn hit_limit(rt: &mut Runtime<State>, resets_at: Value) {
    fail_turn(rt, "Antigravity reached its usage limit", json!({ "errorKind": "quota_exhausted", "agent": "antigravity", "resetsAt": resets_at }));
}

#[test]
fn an_antigravity_limit_reads_the_accounts_again_and_skips_limited_ones() {
    let mut rt = antigravity_chat(claude_snapshot(json!({}), json!({})));
    let lists = |rt: &Runtime<State>| calls(&rt.state, WsRequestType::ListAntigravityAccounts).len();
    let before = lists(&rt);
    hit_limit(&mut rt, json!(2_000_000_000_000_u64));
    assert_eq!(lists(&rt), before + 1, "the limit asks for the list");
    settle(&mut rt);
    assert_eq!(lists(&rt), before + 1, "once");
    assert!(shows(&rt, "Switch to Work and continue"));
    let mut fresh = claude_snapshot(json!({}), json!({}));
    fresh["accounts"][1]["limitedUntil"] = json!(2_000_000_000_000_u64);
    answer(&mut rt, WsRequestType::ListAntigravityAccounts, fresh);
    assert!(!present(&rt, &format!("{AGY_DOCK}-switch")), "Work is at its limit too");
    assert!(shows(&rt, "No other account has room left right now."));
    assert!(!present(&rt, &format!("{AGY_DOCK}-dismiss")), "a known reset ends the notice");
    rt.update_if(|s, _| {
        assert!(s.limits_tick(s.now).1.is_some(), "the dock wakes when an Account has room again");
        true
    });
    tap(&mut rt, &format!("{AGY_DOCK}-resume"));
    let (_, set) = calls(&rt.state, WsRequestType::SetAntigravityResume).pop().expect("the continue");
    assert!(set["at"].is_u64());
    assert_eq!(set["at"], json!(2_000_000_000_000_u64));
    hit_limit(&mut rt, json!(2_000_000_000_000_u64));
    assert_eq!(lists(&rt), before + 2, "the same limit again reads the list again");
}

#[test]
fn an_antigravity_limit_with_no_reset_can_be_dismissed_and_comes_back_later() {
    let mut rt = antigravity_chat(lone_snapshot());
    hit_limit(&mut rt, Value::Null);
    assert!(shows(&rt, "The reset time is unknown."), "{:?}", texts(&rt));
    assert!(!shows(&rt, "It resets soon."));
    assert!(!shows(&rt, "No other account has room left right now."), "there is no other account");
    tap(&mut rt, &format!("{AGY_DOCK}-dismiss"));
    settle(&mut rt);
    assert!(!present(&rt, AGY_DOCK));
    assert!(!present(&rt, AGY_ERROR), "the same turn's error goes with it");
    hit_limit(&mut rt, Value::Null);
    assert!(present(&rt, AGY_DOCK), "a later limit shows again");
}

#[test]
fn a_newer_error_of_another_kind_replaces_an_antigravity_limit_with_no_reset() {
    let mut rt = antigravity_chat(claude_snapshot(json!({}), json!({})));
    hit_limit(&mut rt, Value::Null);
    assert!(shows(&rt, "The reset time is unknown. Switch to Work and continue?"), "{:?}", texts(&rt));
    rt.update_if(|s, _| {
        s.acp_step(model::acp::Event::SendPrompt(CHAT.into(), "wait".into()));
        true
    });
    settle(&mut rt);
    assert!(present(&rt, AGY_DOCK), "a turn that only started keeps the notice");
    let (call, _) = calls(&rt.state, WsRequestType::SendPrompt).pop().expect("the prompt");
    rt.update_if(|s, _| {
        let error = troupe_protocol::ws::WsError { code: "internal".into(), message: "nope".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, AGY_DOCK));
    assert!(present(&rt, AGY_ERROR), "the refused prompt's error shows");

    hit_limit(&mut rt, Value::Null);
    assert!(present(&rt, AGY_DOCK));
    fail_turn(&mut rt, "Internal error", Value::Null);
    assert!(!present(&rt, AGY_DOCK));
    assert!(present(&rt, AGY_ERROR), "the failed turn's error shows");

    hit_limit(&mut rt, json!(2_000_000_000_000_u64));
    fail_turn(&mut rt, "Internal error", Value::Null);
    assert!(present(&rt, AGY_DOCK), "a limit with a known reset stays");
}

/// Not a check: renders the Antigravity limit notice with no reset time and the Antigravity
/// usage meters to `antigravity-*.png` in the temp dir, for the PR.
/// `cargo test -p troupe-app antigravity_limit_png -- --ignored`
#[test]
#[ignore]
fn antigravity_limit_png() {
    use model::settings::accounts::Provider;
    use ui::composer::limit_dock::{LimitDock, OnLimit};

    fn save<S: 'static>(rt: &mut Runtime<S>, key: &str, name: &str) {
        rt.frame(2.0);
        rt.frame(4.0);
        let px = rt.capture_subtree_pixels(key).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("antigravity-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    fn alone(dock: &LimitDock, _: &mut rune::Cx<LimitDock>) -> rune::El {
        let t = theme::tokens("termul", true);
        let on: OnLimit<LimitDock> = std::rc::Rc::new(|_, _| {});
        rune::col().w_full().child(rune::col().key("shot").w_full().fill(t.colors.background).child(ui::composer::limit_dock::limit_dock(t, dock, &on)))
    }

    let mut full = claude_snapshot(json!({}), json!({}));
    full["accounts"][1]["limitedUntil"] = json!(4_000_000_000_000_u64);
    for (name, snapshot) in [("switch", claude_snapshot(json!({}), json!({}))), ("no-room", full), ("one-account", lone_snapshot())] {
        let mut rt = antigravity_chat(snapshot);
        hit_limit(&mut rt, Value::Null);
        for (size, width, phone) in [("desktop", 720.0, false), ("phone", 358.0, true)] {
            let dock = rt.state.limit_dock(theme::tokens("termul", true), CHAT, phone, true).expect("the notice");
            let mut shot = Runtime::new(dock, alone, (width, 400.0), rune::Env::new(true, 1.0));
            shot.set_touch_controls(phone);
            save(&mut shot, "shot", &format!("limit-{name}-{size}"));
        }
    }

    let iso = |hours: i64| (chrono::Utc::now() + chrono::TimeDelta::hours(hours)).to_rfc3339();
    let window = |label: &str, percent: f64, hours: i64| json!({ "kind": "model", "label": label, "modelId": label, "percent": percent, "resetsAt": iso(hours) });
    let usage = json!({ "usage": [{ "accountId": "personal", "status": "ok", "planType": "Google AI Pro", "checkedAt": crate::ids::now_ms(), "message": null, "windows": [
        window("Gemini Models · Weekly Limit Remaining", 9.0, 80),
        window("Claude and GPT models · Weekly Limit Remaining", 84.0, 60),
        window("Gemini Models · Five Hour Limit Remaining", 100.0, 3),
    ] }] });
    for (size, width) in [("desktop", 1280.0), ("phone", 390.0)] {
        let mut rt = crate::tests::runtime_at((width, 2400.0));
        rt.set_touch_controls(size == "phone");
        rt.update_if(|s, _| {
            s.open_settings(Some(crate::settings_accounts::PAGE));
            true
        });
        rt.frame(0.4);
        answer(&mut rt, WsRequestType::ListAntigravityAccounts, lone_snapshot());
        answer(&mut rt, WsRequestType::ListAntigravityUsage, usage.clone());
        rt.update_if(|s, _| {
            s.account_group_mut(Provider::Antigravity).refreshing = false;
            true
        });
        save(&mut rt, "antigravity-accounts", &format!("usage-{size}"));
    }
}
