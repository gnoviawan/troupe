use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::agent_menu::SwitchAct;

use crate::State;
use crate::composer::Host;

const CHAT: &str = "chat-1";

fn host() -> Host {
    Host::Chat(CHAT.into())
}

/// A launched Claude chat in `/work` with Claude and Gemini configured.
fn claude_chat() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.agents_loaded(Some(json!([
        { "id": "claude", "name": "Claude", "command": "claude-acp" },
        { "id": "gemini", "name": "Gemini", "command": "gemini-acp" },
    ])));
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        let launch = crate::launch::Launch {
            project_id: "p-a".into(),
            pane: None,
            spawn: serde_json::Value::Null,
            worktree_progress: None, worktree: None, handoff: None, replaces: None,
            config_id: "claude".into(),
            cwd: "/work".into(),
            send: ui::composer::Send::Text { text: String::new() },
            saved: None,
        };
        s.install_launched_chat(CHAT, "agent-1", &launch);
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
        s.sync_chats();
        true
    });
    rt.frame(0.05);
    rt
}

/// The calls of `kind` sent so far, with their ids.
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

fn answer(rt: &mut Runtime<State>, kind: WsRequestType, result: Value) {
    let (call, _) = calls(&rt.state, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent"));
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Ok(Some(result.clone())) });
        true
    });
    rt.frame(0.2);
}

fn act(rt: &mut Runtime<State>, act: SwitchAct) {
    rt.update_if(|s, tx| {
        s.composer_switch(&host(), act.clone(), tx);
        true
    });
    rt.frame(0.1);
}

fn event(rt: &mut Runtime<State>, value: Value) {
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value(value.clone()).expect("event"));
        s.flush_chat();
        true
    });
    rt.frame(0.1);
}

/// Arms a switch to Gemini and answers the target's warm-up.
fn armed_to_gemini() -> Runtime<State> {
    let mut rt = claude_chat();
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": {}, "authMethods": [] }));
    rt
}

#[test]
fn the_chat_menu_lists_every_agent_and_a_pick_arms_the_switch() {
    let mut rt = claude_chat();
    let view = rt.state.switch_view(&host()).expect("a chat has a switch");
    let agents: Vec<(&str, bool)> = view.agents.iter().map(|a| (a.name.as_str(), a.picked)).collect();
    assert_eq!(agents, [("Claude", true), ("Gemini", false)], "the chat's own agent is picked");
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    let spawns = calls(&rt.state, WsRequestType::SpawnAgent);
    assert_eq!(spawns.len(), 1, "arming warms the target");
    assert_eq!(spawns[0].1["config"]["configId"], "gemini");
    assert_eq!(rt.state.armed_config(CHAT).as_deref(), Some("gemini"));
    assert_eq!(rt.state.agent_label(&host()).as_deref(), Some("→ Gemini"));
    let visual = crate::agent_icons::shown_data(&rt.state, &host()).expect("the armed chip has an agent visual");
    assert_eq!(visual.agent_id.as_deref(), Some("gemini"), "the chip glyph follows the armed target");
    assert_eq!(visual.name.as_deref(), Some("Gemini"));
    let view = rt.state.switch_view(&host()).expect("switch");
    assert_eq!(view.armed.as_deref(), Some("Gemini"));
    assert!(crate::tests::present(&rt, "composer-chat-chat-1-agent-switch-cancel"), "an armed chip has its cancel button");
}

#[test]
fn cancel_keeps_the_chat_on_its_agent() {
    let mut rt = armed_to_gemini();
    crate::tests::tap(&mut rt, "composer-chat-chat-1-agent-switch-cancel");
    assert_eq!(rt.state.armed_config(CHAT), None);
    assert_eq!(rt.state.agent_label(&host()).as_deref(), Some("Claude"));
    assert!(!crate::tests::present(&rt, "composer-chat-chat-1-agent-switch-cancel"));
}

#[test]
fn a_busy_chat_holds_the_pick_until_the_turn_is_cancelled() {
    let mut rt = claude_chat();
    event(&mut rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "blocks": [{ "type": "text", "text": "hi" }] }, 3] }));
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    assert!(calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "a busy chat does not arm");
    let view = rt.state.switch_view(&host()).expect("switch");
    assert_eq!(view.busy, Some(("Claude".to_owned(), true)), "the menu offers Wait and Cancel turn and switch");
    act(&mut rt, SwitchAct::CancelTurnAndSwitch);
    assert_eq!(calls(&rt.state, WsRequestType::CancelPrompt).len(), 1, "the turn is stopped first");
    assert!(calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "the arm waits for the turn to end");
    event(&mut rt, json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "cancelled" }, 4] }));
    assert_eq!(calls(&rt.state, WsRequestType::SpawnAgent).len(), 1, "the switch arms once the turn ended");
    assert_eq!(rt.state.armed_config(CHAT).as_deref(), Some("gemini"));
}

#[test]
fn two_chats_each_keep_their_own_cancel_then_switch() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let launch = crate::launch::Launch {
            project_id: "p-a".into(),
            pane: None,
            spawn: serde_json::Value::Null,
            worktree_progress: None, worktree: None, handoff: None, replaces: None,
            config_id: "claude".into(),
            cwd: "/work".into(),
            send: ui::composer::Send::Text { text: String::new() },
            saved: None,
        };
        s.install_launched_chat("chat-2", "agent-1", &launch);
        true
    });
    let cancel_then_switch = |rt: &mut Runtime<State>, chat: &str| {
        event(rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": chat, "turnId": format!("t-{chat}"), "blocks": [] }, 3] }));
        rt.update_if(|s, tx| {
            let host = Host::Chat(chat.into());
            s.composer_switch(&host, SwitchAct::Agent("gemini".into()), tx);
            s.composer_switch(&host, SwitchAct::CancelTurnAndSwitch, tx);
            true
        });
        rt.frame(0.1);
    };
    cancel_then_switch(&mut rt, CHAT);
    cancel_then_switch(&mut rt, "chat-2");
    assert_eq!(calls(&rt.state, WsRequestType::CancelPrompt).len(), 2, "both turns are stopped");
    for chat in [CHAT, "chat-2"] {
        event(&mut rt, json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": chat, "turnId": format!("t-{chat}"), "stopReason": "cancelled" }, 4] }));
    }
    assert_eq!(rt.state.armed_config(CHAT).as_deref(), Some("gemini"), "the first chat's switch still arms");
    assert_eq!(rt.state.armed_config("chat-2").as_deref(), Some("gemini"));
}

#[test]
fn wait_drops_the_held_pick() {
    let mut rt = claude_chat();
    event(&mut rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "blocks": [] }, 3] }));
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    act(&mut rt, SwitchAct::Wait);
    assert_eq!(rt.state.switch_view(&host()).expect("switch").busy, None);
    assert!(calls(&rt.state, WsRequestType::CancelPrompt).is_empty());
}

#[test]
fn the_next_send_runs_the_switch_and_the_tab_follows_the_new_session() {
    let mut rt = armed_to_gemini();
    if let Some((_, warm)) = calls(&rt.state, WsRequestType::CreateSession).pop() {
        assert_eq!(warm["ephemeral"], true, "the target's warm session");
        answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "warm-1" }));
    }
    rt.update_if(|s, _| {
        s.draft_mut(&host()).edit.insert("carry on");
        true
    });
    rt.update_if(|s, _| {
        s.composer_send(&host());
        true
    });
    rt.frame(0.1);
    let create = calls(&rt.state, WsRequestType::CreateSession);
    let promote = calls(&rt.state, WsRequestType::PromoteSession);
    let target = if let Some((_, payload)) = promote.last() {
        answer(&mut rt, WsRequestType::PromoteSession, Value::Null);
        payload["sessionId"].as_str().expect("promoted").to_owned()
    } else {
        let (_, payload) = create.last().expect("the switch creates a session").clone();
        assert_eq!(payload["agentId"], "agent-2");
        answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "chat-2" }));
        "chat-2".to_owned()
    };
    let markers = calls(&rt.state, WsRequestType::RecordAgentSwitch);
    assert_eq!(markers.len(), 1, "the host records the marker");
    assert_eq!(markers[0].1["sessionId"], CHAT);
    assert_eq!(markers[0].1["toConfigId"], "gemini");
    assert_eq!(markers[0].1["newSessionId"], target.as_str());
    answer(&mut rt, WsRequestType::RecordAgentSwitch, Value::Null);
    assert!(rt.state.session.chat.loaded.contains(&target), "the new session is followed live");
    let tabs: Vec<String> = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned()))
        .collect();
    assert!(tabs.iter().any(|t| t.contains(&target)) && !tabs.iter().any(|t| t.contains(CHAT)), "the tab shows {target}: {tabs:?}");
    let prompts = calls(&rt.state, WsRequestType::SendPrompt);
    assert_eq!(prompts.last().map(|(_, p)| p["sessionId"].clone()), Some(json!(target)), "the handoff goes to the new session");
    let switches = &rt.state.session.chat.acp.agent_switches[&target];
    assert_eq!(switches.len(), 1, "the new session's transcript holds the separator");
    assert_eq!(switches[0]["toConfigId"], "gemini");
    let id = switches[0]["id"].as_str().expect("marker id").to_owned();
    rt.frame(0.3);
    assert!(crate::tests::present(&rt, &format!("{id}-toggle")), "the transcript draws the separator {id}");
    answer(&mut rt, WsRequestType::SendPrompt, json!({ "receipt": "accepted" }));
    assert!(rt.state.session.composer.switch_sends.is_empty() && typed(&rt).is_empty(), "nothing comes back");
}

fn payload(id: &str, config: &str, switches: Value) -> Value {
    json!({
        "metadata": { "id": id, "agentId": "agent-old", "agentConfigId": config, "cwd": "/work", "projectId": "p-a",
            "title": format!("Chat {id}"), "status": "closed", "createdAt": 5, "lastSeq": 3 },
        "messages": [
            { "id": format!("turn:{id}-1"), "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": format!("ask {id}") }] },
            { "id": format!("{id}-m2"), "role": "agent", "seq": 2, "timestamp": 2, "streaming": false, "blocks": [{ "type": "text", "text": format!("answer {id}") }] },
        ],
        "toolCalls": [],
        "switches": switches,
    })
}

fn settle(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.flush_chat();
        true
    });
    rt.frame(0.3);
}

#[test]
fn a_reopened_switched_chat_opens_its_continuation_with_the_whole_transcript() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("old".into(), None));
        // A test state has no link, so `sync_chats` asks for nothing; reopen as it would.
        s.sync_chats();
        s.reopen_chat("old");
        true
    });
    rt.frame(0.1);
    let marker = json!([{ "id": "switch:seq-3", "seq": 3, "fromConfigId": "claude", "toConfigId": "gemini",
        "newSessionId": "new", "summaryText": "", "timestamp": 3 }]);
    let reads = |s: &State, kind| calls(s, kind).into_iter().map(|(_, p)| p["sessionId"].clone()).collect::<Vec<_>>();
    let (tail, full) = (WsRequestType::GetSessionPayloadTail, WsRequestType::GetSessionPayload);
    assert_eq!(reads(&rt.state, tail), [json!("old")], "the tab reopens through the model's history read");
    answer(&mut rt, tail, payload("old", "claude", marker));
    settle(&mut rt);
    assert_eq!(reads(&rt.state, full), [json!("new")], "the walk reads the continuation");
    answer(&mut rt, full, payload("new", "gemini", json!([])));
    settle(&mut rt);
    assert_eq!(reads(&rt.state, tail), [json!("old"), json!("new")], "then opens it");
    answer(&mut rt, tail, payload("new", "gemini", json!([])));
    settle(&mut rt);
    answer(&mut rt, WsRequestType::ListAgents, json!([]));
    settle(&mut rt);
    let spawns = calls(&rt.state, WsRequestType::SpawnAgent);
    assert_eq!(spawns.last().map(|(_, p)| p["config"]["configId"].clone()), Some(json!("gemini")), "on the agent it ended with");
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-9", "capabilities": { "loadSession": true }, "authMethods": [] }));
    settle(&mut rt);
    let loads = calls(&rt.state, WsRequestType::LoadSession);
    assert_eq!(loads.last().map(|(_, p)| p["sessionId"].clone()), Some(json!("new")));
    answer(&mut rt, WsRequestType::LoadSession, json!({}));
    settle(&mut rt);
    let tabs: Vec<String> = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned()))
        .collect();
    assert!(tabs.iter().any(|t| t.ends_with("new")) && !tabs.iter().any(|t| t.ends_with("old")), "the tab moved: {tabs:?}");
    let ids: Vec<&str> = rt.state.session.chat.acp.messages["new"].iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["switch-splice:old:turn:old-1", "switch-splice:old:old-m2", "turn:new-1", "new-m2"]);
    assert!(rt.state.session.chat.loaded.contains("new"), "the continuation is followed live");
}

#[test]
fn a_session_create_that_needs_sign_in_authenticates_the_target_agent() {
    let mut rt = claude_chat();
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    let methods = json!([{ "id": "oauth", "name": "Sign in", "type": "agent" }]);
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": {}, "authMethods": methods }));
    let (call, _) = calls(&rt.state, WsRequestType::CreateSession).pop().expect("the target's warm session");
    rt.update_if(|s, _| {
        let error = WsError { code: "agent_auth_required".into(), message: "Authentication required".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    rt.frame(0.2);
    let sent: Vec<Value> = calls(&rt.state, WsRequestType::AuthenticateAgent).into_iter().map(|(_, p)| p).collect();
    assert_eq!(sent, [json!({ "agentId": "agent-2", "methodId": "oauth" })], "the model's sign-in goes to the host");
}

#[test]
fn an_armed_switch_checks_images_against_its_target() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": { "promptCapabilities": { "image": true } } }));
        true
    });
    assert_eq!(rt.state.image_capable(&host()), Some(true), "the chat's own agent takes images");
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    assert_eq!(rt.state.image_capable(&host()), Some(false), "a target not warmed yet takes none");
    let caps = json!({ "promptCapabilities": { "image": true } });
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": caps, "authMethods": [] }));
    answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "warm-1" }));
    assert_eq!(rt.state.image_capable(&host()), Some(true), "the armed target does");
}

/// A busy chat whose user chose Cancel turn and switch to Gemini.
fn cancelling_to_gemini() -> Runtime<State> {
    let mut rt = claude_chat();
    event(&mut rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "blocks": [] }, 3] }));
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    act(&mut rt, SwitchAct::CancelTurnAndSwitch);
    rt
}

fn turn_ends(rt: &mut Runtime<State>) {
    event(rt, json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "cancelled" }, 4] }));
}

#[test]
fn cancel_then_switch_gives_up_when_the_turn_outlasts_five_seconds() {
    let mut rt = cancelling_to_gemini();
    let start = rt.state.now;
    let (gave_up, due) = rt.state.expire_pending_arms(start + 4.9);
    assert!(!gave_up, "still waiting before 5 s");
    assert_eq!(due, Some(start + 5.0), "the poll wakes at the deadline");
    let (gave_up, due) = rt.state.expire_pending_arms(start + 5.0);
    assert!(gave_up && due.is_none(), "the wait ends at 5 s");
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(toasts, ["Could not switch the agent: Error: timed out waiting for turn to clear"]);
    turn_ends(&mut rt);
    assert!(calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "a late turn end arms nothing");
    assert_eq!(rt.state.armed_config(CHAT), None);
}

#[test]
fn cancel_wait_or_keeping_the_agent_drops_a_held_cancel_then_switch() {
    let keep = SwitchAct::Agent("claude".into());
    for drop in [SwitchAct::Cancel, SwitchAct::Wait, keep] {
        let mut rt = cancelling_to_gemini();
        act(&mut rt, drop.clone());
        turn_ends(&mut rt);
        assert!(calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "{drop:?} drops the held switch");
        assert_eq!(rt.state.armed_config(CHAT), None);
    }
}

#[test]
fn closing_the_chat_drops_its_held_cancel_then_switch() {
    let mut rt = cancelling_to_gemini();
    rt.update_if(|s, _| {
        let (pane, tab) = model::workspace::leaves(s.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter().map(|tab| (leaf.id.clone(), tab.id().to_owned())))
            .find(|(_, id)| id.contains(CHAT))
            .expect("the chat's tab");
        s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
        s.sync_chats();
        true
    });
    turn_ends(&mut rt);
    assert!(calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "a closed chat arms nothing");
}

#[test]
fn an_armed_switchs_fast_mode_and_context_follow_the_picks_it_holds() {
    use ui::composer::selector::SelectorAct;
    let mut rt = claude_chat();
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    rt.update_if(|s, _| {
        let options = json!([
            { "id": "fast", "name": "Fast mode", "category": "model_config", "type": "select", "currentValue": "off",
              "options": [{ "value": "off", "name": "Off" }, { "value": "on", "name": "On" }] },
            { "id": "context", "name": "Context", "category": "model_config", "type": "select", "currentValue": "200k",
              "options": [{ "value": "200k", "name": "200K" }, { "value": "1m", "name": "1M" }] },
        ]);
        s.session.chat.acp.agent_options_cache.insert("gemini".into(), json!({ "configOptions": options }));
        true
    });
    let held = |rt: &Runtime<State>, option: &str| {
        rt.state.session.chat.acp.sessions[CHAT].rest["switching"]["pendingOptions"]["configValues"][option].clone()
    };
    let shown = |rt: &Runtime<State>, id: &str| {
        let spec = rt.state.selector_spec(&host(), ui::composer::view::Place::Chat).expect("a selector");
        spec.edit_sections.iter().find(|s| s.id() == id).cloned().expect("the section")
    };
    let selector = |rt: &mut Runtime<State>, a: SelectorAct| {
        rt.update_if(|s, tx| {
            s.selector_act(&host(), a.clone(), tx);
            true
        });
    };
    let toggle = SelectorAct::ToggleOption { option_id: "fast".into(), checked: true };
    selector(&mut rt, toggle.clone());
    assert_eq!(held(&rt, "fast"), "on");
    assert!(matches!(shown(&rt, "fast"), model::selector::ChoiceSection::Toggle { checked: true, .. }));
    selector(&mut rt, toggle);
    assert_eq!(held(&rt, "fast"), "off", "the second press turns it off again");

    selector(&mut rt, SelectorAct::SetOption { option_id: "context".into(), value: "1m".into() });
    assert_eq!(held(&rt, "context"), "1m");
    let model::selector::ChoiceSection::Radio { value, .. } = shown(&rt, "context") else { panic!("Context is a choice") };
    assert_eq!(value.as_deref(), Some("1m"), "the held window is marked at once");
}

/// The names the slash menu offers while `/` stands alone in the composer.
fn slash_names(rt: &mut Runtime<State>) -> Vec<String> {
    rt.update_if(|s, _| {
        s.draft_mut(&host()).edit = rune::TextEdit::new("/");
        s.composer_changed(&host());
        true
    });
    let view = rt.state.menu_view(&host());
    view.map(|v| ui::composer::menu::flat(&v.sections).iter().map(|item| item.label.clone()).collect()).unwrap_or_default()
}

#[test]
fn the_slash_menu_offers_the_commands_of_the_agent_the_message_goes_to() {
    let mut rt = claude_chat();
    let offer = |rt: &mut Runtime<State>, chat: &str, name: &str| {
        rt.state.session.chat.acp.commands.insert(chat.into(), vec![json!({ "name": name, "description": "" })]);
    };
    offer(&mut rt, CHAT, "compact");
    let has = |names: &[String], name: &str| names.iter().any(|n| n.contains(name));
    assert!(has(&slash_names(&mut rt), "compact"));
    act(&mut rt, SwitchAct::Agent("gemini".into()));
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": {}, "authMethods": [] }));
    assert!(!has(&slash_names(&mut rt), "compact"), "Claude's command is no use to Gemini");
    answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "warm-1" }));
    assert!(!has(&slash_names(&mut rt), "compact"));
    offer(&mut rt, "warm-1", "memory");
    let names = slash_names(&mut rt);
    assert!(has(&names, "memory") && !has(&names, "compact"), "{names:?}");
    act(&mut rt, SwitchAct::Cancel);
    assert!(has(&slash_names(&mut rt), "compact"), "back on Claude");
}

fn send(rt: &mut Runtime<State>, text: &str) {
    rt.update_if(|s, _| {
        s.draft_mut(&host()).edit.insert(text);
        s.composer_send(&host());
        true
    });
    rt.frame(0.1);
}

fn typed(rt: &Runtime<State>) -> String {
    rt.state.draft(&host()).map(|draft| draft.edit.text.clone()).unwrap_or_default()
}

/// Refuses every call of `kind` that is out.
fn refuse(rt: &mut Runtime<State>, kind: WsRequestType) {
    let (call, _) = calls(&rt.state, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent"));
    rt.update_if(|s, _| {
        let error = WsError { code: "failed".into(), message: "no".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    rt.frame(0.2);
}

#[test]
fn a_message_for_a_switch_that_is_refused_stays_in_the_composer() {
    let mut rt = armed_to_gemini();
    // Another device was faster.
    let theirs = json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "theirs", "content": [{ "type": "text", "text": "hi" }] });
    event(&mut rt, json!({ "_onUserPrompt": [theirs, null] }));
    send(&mut rt, "carry on");
    assert_eq!(typed(&rt), "carry on");
    assert!(calls(&rt.state, WsRequestType::SendPrompt).is_empty());
}

/// Gemini armed with no warm session to take over: the switch has to make its own. The composer
/// holds "carry on" and a file, and sends them.
fn sending_into_a_switch() -> (Runtime<State>, ui::composer::Attachment) {
    let mut rt = armed_to_gemini();
    if !calls(&rt.state, WsRequestType::CreateSession).is_empty() {
        refuse(&mut rt, WsRequestType::CreateSession);
    }
    let file = ui::composer::Attachment::FileRef {
        id: "one.txt".into(),
        name: "one.txt".into(),
        mime_type: "text/plain".into(),
        path: "/work/one.txt".into(),
        preview_url: None,
        app_owned_temp: true,
    };
    rt.update_if(|s, _| {
        s.draft_mut(&host()).attachments.push(file.clone());
        true
    });
    send(&mut rt, "carry on");
    (rt, file)
}

/// Clicks the field and types, as the user would.
fn type_a_letter(rt: &mut Runtime<State>) {
    rt.state.session.host = Some(crate::host::Host::quiet());
    rt.update_if(|_, _| true);
    rt.frame(rt.state.now + 0.3);
    crate::tests::tap(rt, "composer-chat-chat-1-field");
    rt.key(rune::KeyEvent { key: rune::Key::Text("x".into()), mods: rune::Mods::default() });
    rt.frame(rt.state.now + 0.6);
}

#[test]
fn a_message_for_a_switch_stays_in_the_composer_until_the_switch_fails_and_after() {
    let (mut rt, file) = sending_into_a_switch();
    let holds = |rt: &Runtime<State>, what: &str| {
        let draft = rt.state.draft(&host()).expect("a draft");
        assert_eq!((draft.edit.text.as_str(), &draft.attachments), ("carry on", &vec![file.clone()]), "{what}");
    };
    holds(&rt, "while the new agent starts");
    let temps = |rt: &Runtime<State>| rt.state.session.composer.attach.session_temps.get(CHAT).map_or(0, |paths| paths.len());
    assert_eq!(temps(&rt), 1, "a chat deleted meanwhile takes its files along");
    // Whatever writes into a composer leaves this one alone.
    let queued = json!({ "id": "q-1", "blocks": [{ "type": "text", "text": "later" }] });
    rt.update_if(|s, _| {
        s.session.chat.acp.prompt_queues.insert(CHAT.into(), vec![queued.as_object().expect("a prompt").clone().into()]);
        let earlier = json!({ "id": "m-1", "role": "user", "blocks": [{ "type": "text", "text": "an earlier one" }], "streaming": false, "timestamp": 1.0 });
        s.session.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(earlier).expect("a message")]);
        true
    });
    rt.frame(0.3);
    type_a_letter(&mut rt);
    rt.update_if(|s, tx| {
        s.composer_queue(&host(), ui::composer::queue::QueueAct::Edit("q-1".into()), tx);
        s.composer_history_key(&host(), &rune::KeyEvent { key: rune::Key::Up, mods: rune::Mods::default() }, tx);
        true
    });
    holds(&rt, "after keys, a recalled prompt and Edit on a queued one");
    rt.update_if(|s, tx| {
        s.seed_composer(CHAT, "an earlier one", tx);
        true
    });
    holds(&rt, "after Edit on an earlier message");
    assert_eq!(rt.state.session.chat.acp.prompt_queues[CHAT].len(), 1, "the queued prompt is still queued");
    rt.update_if(|s, _| {
        s.session.chat.acp.prompt_queues.clear();
        true
    });
    refuse(&mut rt, WsRequestType::CreateSession);
    // The switch is not over: the agent that was started for it is stopped first.
    send(&mut rt, "");
    assert!(calls(&rt.state, WsRequestType::SendPrompt).is_empty(), "the old agent does not get it meanwhile");
    answer(&mut rt, WsRequestType::KillAgent, Value::Null);
    holds(&rt, "after the switch failed");
    type_a_letter(&mut rt);
    assert_ne!(typed(&rt), "carry on", "it can be edited again");
    rt.state.draft_mut(&host()).edit = rune::TextEdit::new("carry on");
    assert_eq!(temps(&rt), 0, "the file is the draft's again");
    assert!(!rt.state.composer_locked(&host()));
    send(&mut rt, "");
    let sent = calls(&rt.state, WsRequestType::SendPrompt);
    assert_eq!(sent.len(), 1, "it can be sent again, to the agent the chat still has");
    assert_eq!(typed(&rt), "");
}

#[test]
fn a_message_whose_switch_worked_leaves_the_old_chats_composer() {
    let (mut rt, _) = sending_into_a_switch();
    answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "chat-2" }));
    answer(&mut rt, WsRequestType::RecordAgentSwitch, Value::Null);
    answer(&mut rt, WsRequestType::SendPrompt, json!({ "receipt": "accepted" }));
    let draft = rt.state.draft(&host()).expect("a draft");
    assert!(draft.edit.text.is_empty() && draft.attachments.is_empty());
    assert!(!rt.state.composer_locked(&host()));
}

/// [`sending_into_a_switch`] with a file that is on this disk.
fn sending_a_real_file(name: &str) -> (Runtime<State>, std::path::PathBuf) {
    let path = std::path::PathBuf::from(crate::composer_attach::write_temp(b"x", name).expect("a file"));
    let (mut rt, file) = sending_into_a_switch();
    let ui::composer::Attachment::FileRef { id, name, mime_type, .. } = file else { panic!("a file") };
    let real = ui::composer::Attachment::FileRef { id, name, mime_type, path: path.display().to_string(), preview_url: None, app_owned_temp: true };
    rt.update_if(|s, _| {
        s.draft_mut(&host()).attachments = vec![real.clone()];
        s.session.composer.switch_sends.insert(CHAT.into(), ("carry on".into(), vec![real.clone()]));
        s.session.composer.attach.session_temps.clear();
        s.register_sent_temps(CHAT, std::slice::from_ref(&real));
        true
    });
    (rt, path)
}

#[test]
fn a_files_message_survives_the_old_chat_closing_during_the_switch_but_not_its_deletion() {
    let (mut rt, path) = sending_a_real_file("closed");
    rt.state.run_agent_command(model::acp::Effect::DeleteSessionTempFiles { session_id: CHAT.into(), deleted: false, queued: Vec::new() });
    assert!(path.exists(), "the switch can still fail, and the message come back");
    delete_the_chat(&mut rt);
    assert!(!path.exists(), "nothing comes back to a deleted chat");
}

/// The composer of an edited message takes its files along when its chat leaves the screen.
#[test]
fn the_new_chat_keeps_the_files_of_an_edited_message() {
    let (mut rt, path) = sending_a_real_file("edited");
    rt.state.composer_draft_seeded(&host());
    rt.state.run_agent_command(model::acp::Effect::RemapChatTab { from: CHAT.into(), to: "chat-2".into() });
    rt.state.composer_unmount_seeded(&host());
    assert!(path.exists());
    let temps = &rt.state.session.composer.attach.session_temps;
    assert_eq!(temps.get("chat-2").map(|paths| paths.len()), Some(1), "it goes with the new chat");
    let _ = std::fs::remove_file(path);
}

/// The agent was switched in another window, and the chat that goes on is open here in a second pane.
#[test]
fn a_chat_switched_elsewhere_shows_once_when_its_new_session_is_open_here_too() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let pane = s.session.workspace.tree().active_pane_id.clone();
        let new = model::workspace::Tab::AgentChat { id: "chat-chat-2".into(), session_id: "chat-2".into(), mount_key: None };
        s.session.workspace.step(model::workspace::Event::SplitPane(pane, model::workspace::Direction::Horizontal, new, None, None));
        s.run_agent_command(model::acp::Effect::RemapChatTab { from: CHAT.into(), to: "chat-2".into() });
        true
    });
    assert_eq!(rt.state.open_chat_tabs(), ["chat-2"]);
}

fn delete_the_chat(rt: &mut Runtime<State>) {
    event(rt, json!({ "deleteHistorySession": CHAT }));
    answer(rt, WsRequestType::DeleteSession, Value::Null);
}

/// The tab of an edited message's chat closes while the switch runs.
fn closing_the_tab_of_an_edited_message(name: &str) -> (Runtime<State>, std::path::PathBuf) {
    let (mut rt, path) = sending_a_real_file(name);
    rt.state.composer_draft_seeded(&host());
    rt.state.composer_drafts_tick();
    remove_the_tab(&mut rt);
    rt.state.composer_drafts_tick();
    (rt, path)
}

fn remove_the_tab(rt: &mut Runtime<State>) {
    let tabs = |s: &State| -> Vec<String> {
        let leaves = model::workspace::leaves(s.session.workspace.root());
        leaves.iter().flat_map(|l| &l.tabs).filter(|t| matches!(t, model::workspace::Tab::AgentChat { session_id, .. } if session_id == CHAT)).map(|t| t.id().to_owned()).collect()
    };
    rt.update_if(|s, _| {
        for tab in tabs(s) {
            s.session.workspace.step(model::workspace::Event::RemoveTab(tab));
        }
        s.sync_chats();
        true
    });
    rt.frame(rt.state.now + 0.3);
    assert!(tabs(&rt.state).is_empty() && !rt.state.session.chat.acp.book.open_chat_tabs.contains(CHAT));
}

/// Once it was sent again or thrown away, the next text is a draft like any other: closing the
/// chat ends the state that kept it out of storage.
#[test]
fn what_is_written_after_a_message_that_came_back_is_an_ordinary_draft() {
    for resend in [true, false] {
        let (mut rt, path) = sending_a_real_file("again");
        rt.state.composer_draft_seeded(&host());
        refuse(&mut rt, WsRequestType::CreateSession);
        answer(&mut rt, WsRequestType::KillAgent, Value::Null);
        let kept = |rt: &Runtime<State>| rt.state.session.composer.saved.by_host.get(&host()).is_some_and(|s| s.returned);
        assert!(kept(&rt), "it came back");
        if resend {
            send(&mut rt, "carry on");
            assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), 1);
        } else {
            rt.state.draft_mut(&host()).attachments.clear();
            rt.state.draft_mut(&host()).edit.clear();
            rt.state.composer_changed(&host());
        }
        rt.state.draft_mut(&host()).edit = rune::TextEdit::new("something else");
        rt.state.composer_changed(&host());
        assert!(!kept(&rt), "resend {resend}");
        rt.state.composer_unmount_seeded(&host());
        assert!(!rt.state.session.composer.saved.by_host.get(&host()).is_some_and(|s| s.seeded), "resend {resend}: drafts are saved again");
        let _ = std::fs::remove_file(path);
    }
}

/// The new chat closes, or is deleted, before the host confirms its first message.
#[test]
fn the_files_go_when_the_new_chat_is_over_before_the_switch_is() {
    for deleted in [false, true] {
        let (mut rt, path) = sending_a_real_file("new-closed");
        answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "chat-2" }));
        answer(&mut rt, WsRequestType::RecordAgentSwitch, Value::Null);
        assert!(path.exists() && rt.state.session.chat.acp.sessions.contains_key("chat-2"));
        if deleted {
            rt.state.session.chat.acp.sessions.remove("chat-2");
        } else {
            rt.state.session.chat.acp.sessions.get_mut("chat-2").expect("the new chat").status = model::acp::types::SessionStatus::Closed;
        }
        // A message that waits in the new chat has a file too, and the queue outlives a close.
        let waiting = crate::composer_attach::write_temp(b"y", "waiting").expect("a file");
        let link = json!({ "id": "q1", "blocks": [{ "type": "resource_link", "uri": ui::composer::file_url(&waiting) }] });
        rt.state.session.chat.acp.prompt_queues.insert("chat-2".into(), vec![serde_json::from_value(link).expect("a queued message")]);
        rt.state.session.composer.attach.session_temps.entry("chat-2".into()).or_default().insert(waiting.clone());
        rt.state.switch_send_arrived(CHAT, "chat-2");
        assert!(!path.exists(), "deleted {deleted}");
        let left = rt.state.session.composer.attach.session_temps.get("chat-2").cloned().unwrap_or_default();
        assert_eq!(left.into_iter().collect::<Vec<_>>(), [waiting.clone()], "deleted {deleted}");
        assert!(std::path::Path::new(&waiting).exists());
        let _ = std::fs::remove_file(waiting);
    }
}

/// The tab closes and the switch fails before the app looks at its composers again.
#[test]
fn an_edited_message_survives_its_tab_closing_as_the_switch_fails() {
    let (mut rt, path) = sending_a_real_file("same-poll");
    rt.state.composer_draft_seeded(&host());
    rt.state.composer_drafts_tick();
    refuse(&mut rt, WsRequestType::CreateSession);
    remove_the_tab(&mut rt);
    answer(&mut rt, WsRequestType::KillAgent, Value::Null);
    assert!(rt.state.session.composer.switch_sends.is_empty(), "the switch is over");
    // The restores and the drafts each see the chat leave, and it can open and close again.
    for _ in 0..2 {
        rt.state.composer_unmount_seeded(&host());
        rt.state.composer_drafts_tick();
        assert_eq!(typed(&rt), "carry on");
        assert!(path.exists());
        rt.state.session.composer.saved.mounted.insert(host());
    }
    let resent = rt.state.draft(&host()).expect("a draft").attachments.clone();
    rt.state.draft_mut(&host()).edit.clear();
    rt.state.draft_mut(&host()).attachments.clear();
    rt.state.composer_unmount_seeded(&host());
    assert!(rt.state.draft(&host()).is_none(), "without the message, closing starts afresh");

    // Edit on another message replaces the one that came back.
    rt.state.session.composer.saved.by_host.entry(host()).or_default().returned = true;
    rt.state.composer_draft_seeded(&host());
    rt.state.draft_mut(&host()).attachments = resent;
    rt.state.composer_unmount_seeded(&host());
    assert!(!path.exists(), "a new edit that was never sent goes with its chat");
}

#[test]
fn an_edited_message_outlives_its_tab_until_the_switch_is_over() {
    let (mut rt, path) = closing_the_tab_of_an_edited_message("tab-fails");
    refuse(&mut rt, WsRequestType::CreateSession);
    answer(&mut rt, WsRequestType::KillAgent, Value::Null);
    assert!(rt.state.session.composer.switch_sends.is_empty(), "the switch is over");
    assert_eq!(typed(&rt), "carry on");
    assert!(path.exists());
    delete_the_chat(&mut rt);
    assert!(!path.exists() && rt.state.draft(&host()).is_none(), "a deleted chat keeps nothing");

    let (mut rt, path) = closing_the_tab_of_an_edited_message("tab-works");
    answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "chat-2" }));
    answer(&mut rt, WsRequestType::RecordAgentSwitch, Value::Null);
    // The old session closes, and its transcript with the link to the new chat goes.
    event(&mut rt, json!({ "_onSessionClosed": { "agentId": "agent-1", "sessionId": CHAT } }));
    rt.state.session.chat.acp.book.open_chat_tabs.remove(CHAT);
    answer(&mut rt, WsRequestType::SendPrompt, json!({ "receipt": "accepted" }));
    assert!(rt.state.session.composer.switch_sends.is_empty());
    assert!(path.exists() && rt.state.draft(&host()).is_none(), "the old draft goes, the file stays");
    assert!(rt.state.session.composer.attach.session_temps.get("chat-2").is_some_and(|paths| paths.len() == 1), "it goes with the new chat");
    let _ = std::fs::remove_file(path);
}
