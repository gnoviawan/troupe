use client::ws::{Command, Output};
use model::acp::types::SessionStatus;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::tests::{present, tap};

fn chat() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt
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

fn with_user_turn(s: &mut State) {
    let message = serde_json::from_value(json!({
        "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": "hello" }], "streaming": false, "timestamp": 1.0
    }))
    .expect("a message");
    s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(message);
}

fn set(rt: &mut Runtime<State>, f: impl Fn(&mut State)) {
    rt.update_if(|s, _| {
        f(s);
        true
    });
    rt.frame(0.1);
    rt.frame(0.15);
}

#[test]
fn a_stopped_chat_docks_resume_and_new_chat_over_a_disabled_composer() {
    let mut rt = chat();
    // A failed resume: a clean stop would keep its composer instead (`isResumableStop`).
    set(&mut rt, |s| {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.status = SessionStatus::Closed;
        session.last_error = Some(Some(format!("Resume failed: {}", crate::chat_lifecycle::RESUME_FAILED_REASON)));
    });
    assert!(present(&rt, "chat-stopped-chat-1"), "the stopped dock shows");
    assert!(present(&rt, "chat-stopped-chat-1-new-chat"));
    let before = calls(&rt.state, WsRequestType::GetSessionPayloadTail).len();
    tap(&mut rt, "chat-stopped-chat-1-action");
    assert_eq!(calls(&rt.state, WsRequestType::GetSessionPayloadTail).len(), before + 1, "Resume chat reopens the chat from its history");
    assert!(!present(&rt, "chat-stopped-chat-1"), "the dock waits while the chat reopens");
    let now = rt.state.now;
    tick(&mut rt, now);
    tick(&mut rt, now + crate::chat_lifecycle::RESUME_GRACE_S);
    assert!(present(&rt, "composer-chat-chat-1-resuming"), "Resuming chat… shows in the composer");
}

#[test]
fn a_resume_that_leaves_the_chat_stopped_records_why() {
    let mut rt = chat();
    set(&mut rt, |s| s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").status = SessionStatus::Closed);
    set(&mut rt, |s| s.resume_stopped_chat("chat-1"));
    let request = rt.state.session.chat.lifecycle_resume_for_test("chat-1").expect("a resume in flight");
    set(&mut rt, |s| s.resume_settled(request));
    let error = rt.state.session.chat.acp.sessions["chat-1"].last_error.clone().flatten().unwrap_or_default();
    assert!(error.contains(crate::chat_lifecycle::RESUME_FAILED_REASON), "{error}");
}

#[test]
fn a_crashed_chat_offers_resume_chat_which_restarts_it() {
    let mut rt = chat();
    set(&mut rt, |s| {
        with_user_turn(s);
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.status = SessionStatus::Error;
        session.last_error = Some(Some("Error: agent crashed".into()));
    });
    assert!(rt.state.can_retry_stopped("chat-1"));
    assert!(present(&rt, "chat-error-chat-1-retry"), "the error notice offers Resume chat");
    let before = calls(&rt.state, WsRequestType::GetSessionPayloadTail).len();
    tap(&mut rt, "chat-error-chat-1-retry");
    assert!(rt.state.session.chat.acp.is_retrying_crashed("chat-1"));
    assert_eq!(calls(&rt.state, WsRequestType::GetSessionPayloadTail).len(), before + 1);
}

#[test]
fn reload_stops_the_lone_process_or_asks_first_while_background_work_runs() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").background_commands =
            Some(json!({ "agentId": "agent-1", "commands": [{ "state": "running" }] }));
        s.reload_chat("chat-1");
    });
    assert!(present(&rt, "reload-confirm-reload"), "a running command asks first");
    assert!(calls(&rt.state, WsRequestType::KillAgent).is_empty());
    tap(&mut rt, "reload-confirm-reload");
    assert_eq!(calls(&rt.state, WsRequestType::KillAgent), [json!({ "agentId": "agent-1" })]);
    assert!(rt.state.session.chat.acp.is_reloading("chat-1"));
    assert!(!present(&rt, "reload-confirm-reload"));
}

/// What the frame pump does each poll (the test runtime runs no poll).
pub(crate) fn tick(rt: &mut Runtime<State>, now: f64) -> (bool, Option<f64>) {
    let mut out = (false, None);
    rt.update_if(|s, _| {
        s.now = now;
        out = s.lifecycle_tick(now);
        true
    });
    rt.frame(now);
    out
}

#[test]
fn the_reconnect_pill_and_the_prompt_recheck_wait_out_the_grace() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.session.status = client::link::Status::Reconnecting { tries: 1, delay_s: 1.0 };
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.active_turn = true;
        s.session.chat.acp.prompt_command_states.insert("chat-1".into(), json!({ "turnId": "t1", "outcomeUnknown": false }));
    });
    let (changed, next) = tick(&mut rt, 10.0);
    assert!(!changed);
    assert_eq!(next, Some(10.0 + crate::chat_lifecycle::RECONNECT_GRACE_S), "the poll wakes when the grace runs out");
    assert!(!present(&rt, "chat-transport-chat-1"), "a short drop shows nothing");
    assert!(!present(&rt, "prompt-reconcile-chat-1"));
    let (changed, _) = tick(&mut rt, 12.0);
    assert!(changed);
    assert!(present(&rt, "chat-transport-chat-1"), "a longer drop shows Reconnecting…");
    assert!(present(&rt, "prompt-reconcile-chat-1"), "the unconfirmed prompt shows its re-check");
    set(&mut rt, |s| s.session.status = client::link::Status::Live);
    tick(&mut rt, 12.5);
    assert!(!present(&rt, "chat-transport-chat-1"));
}

#[test]
fn a_host_offline_link_says_host_offline_not_reconnecting() {
    let mut rt = chat();
    set(&mut rt, |s| s.session.status = client::link::Status::HostOffline);
    let (changed, _) = tick(&mut rt, 10.0);
    assert!(changed, "host offline shows the pill at once");
    assert!(present(&rt, "chat-transport-chat-1"));
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Host offline"), "{tree}");
    assert!(!tree.contains("Reconnecting"), "{tree}");
}

#[test]
fn a_chat_on_a_replaced_agent_version_offers_a_new_chat() {
    let mut rt = chat();
    set(&mut rt, |s| {
        let acp = &mut s.session.chat.acp;
        acp.sessions.get_mut("chat-1").expect("the chat").rest.insert("cwd".into(), json!("/work"));
        let entry = acp.session_index.iter_mut().find(|e| e.get("id").and_then(Value::as_str) == Some("chat-1")).expect("the chat's index row");
        entry.insert("agentConfigId".into(), json!("claude"));
        acp.pending_restart_versions.insert("claude".into(), json!("1.2.3"));
    });
    assert!(present(&rt, "pending-restart-chat-1"));
    assert!(present(&rt, "pending-restart-chat-1-new-chat"));
}

#[test]
fn open_new_chat_on_another_project_says_opening_until_its_launcher_shows() {
    let mut rt = chat();
    set(&mut rt, |s| {
        let acp = &mut s.session.chat.acp;
        let session = acp.sessions.get_mut("chat-1").expect("the chat");
        session.rest.insert("cwd".into(), json!("/w/beta"));
        session.rest.insert("projectId".into(), json!("p-b"));
        let entry = acp.session_index.iter_mut().find(|e| e.get("id").and_then(Value::as_str) == Some("chat-1")).expect("the chat's index row");
        entry.insert("agentConfigId".into(), json!("claude"));
        acp.pending_restart_versions.insert("claude".into(), json!("1.2.3"));
    });
    set(&mut rt, |s| s.open_pending_restart_chat("chat-1"));
    assert_eq!(rt.state.new_chat.when_shown.as_deref(), Some("p-b"));
    assert!(rt.state.pending_restart_opening("claude"), "Opening… while beta comes on screen");
    // A second press while it opens does nothing.
    set(&mut rt, |s| s.open_pending_restart_chat("chat-1"));
    assert_eq!(rt.state.new_chat.when_shown.as_deref(), Some("p-b"));
    // Another New chat for a project still coming on screen drops this launcher.
    set(&mut rt, |s| s.new_chat.when_shown = Some("p-c".into()));
    assert!(!rt.state.pending_restart_opening("claude"), "a replaced launcher no longer says Opening…");
    set(&mut rt, |s| s.new_chat.when_shown = None);
    assert!(!rt.state.pending_restart_opening("claude"));
    let (changed, _) = tick(&mut rt, 20.0);
    assert!(changed);
    assert!(rt.state.session.chat.lifecycle.opening.is_empty());
}

#[test]
fn a_resume_refusal_is_told_apart_from_another_refusal_in_the_same_step() {
    let mut rt = chat();
    set(&mut rt, |s| s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").status = SessionStatus::Closed);
    set(&mut rt, |s| s.resume_stopped_chat("chat-1"));
    let request = rt.state.session.chat.lifecycle_resume_for_test("chat-1").expect("a resume in flight");
    // Another action's refusal is not the resume's, even with the resume's open over.
    assert!(!rt.state.resume_rejected(None));
    assert!(!rt.state.resume_rejected(Some(request + 1)));
    assert_eq!(rt.state.session.chat.lifecycle_resume_for_test("chat-1"), Some(request));
    assert!(rt.state.resume_rejected(Some(request)));
    assert_eq!(rt.state.session.chat.lifecycle_resume_for_test("chat-1"), None);
}

#[test]
fn retry_resends_a_last_prompt_with_pills_on_its_rebuilt_wire() {
    let mut rt = chat();
    let token = ui::composer::Pill::File { display: "a.rs".into(), abs_path: "/w/a.rs".into() }.token();
    set(&mut rt, |s| {
        let message = serde_json::from_value(json!({
            "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": format!("fix {token}") }], "streaming": false, "timestamp": 1.0
        }))
        .expect("a message");
        s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(message);
        s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").last_error = Some(Some("Error: boom".into()));
    });
    assert!(rt.state.can_offer_retry("chat-1"), "a prompt with pills can go again");
    set(&mut rt, |s| s.retry_last_turn("chat-1"));
    let sent = calls(&rt.state, WsRequestType::SendPrompt);
    let sent = sent.last().expect("the retry was sent");
    let text = serde_json::to_string(sent).expect("json");
    assert!(text.contains("fix (a.rs)"), "the pill goes as its wire text: {text}");
    assert!(text.contains("file:///w/a.rs"), "the file goes as a resource link: {text}");
}

#[test]
fn retry_resends_the_last_user_prompt_not_a_subagent_wake() {
    let mut rt = chat();
    set(&mut rt, |s| {
        let item = json!({ "kind": "settled", "runId": "r1", "title": "Task", "agentName": "Codex", "state": "completed" });
        let wake = json!({ "type": "text", "text": "Subagent finished", "_meta": { "troupe.dev/subagentUpdate": { "version": 1, "items": [item] } } });
        for message in [
            json!({ "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": "build it" }], "streaming": false, "timestamp": 1.0 }),
            json!({ "id": "turn:t1", "role": "user", "blocks": [wake], "streaming": false, "timestamp": 2.0 }),
        ] {
            s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(serde_json::from_value(message).expect("a message"));
        }
    });
    let blocks = rt.state.last_user_blocks("chat-1").expect("a prompt to send again");
    assert_eq!(blocks[0]["text"], "build it", "the wake is not the user's turn");
}

#[test]
fn an_answer_to_a_post_of_the_hosts_offers_no_retry() {
    for id in ["turn:crew-1", "switch-splice:old:turn:crew-1", "turn:codex-limit-1"] {
        let mut rt = chat();
        set(&mut rt, |s| {
            // The notice after a limit is held back in a member's chat only.
            if id.contains("limit") {
                s.crew.members = vec![serde_json::from_value(json!({ "id": "mia", "name": "Mia", "chatId": "chat-1" })).expect("a member")];
            }
            let messages = s.session.chat.acp.messages.entry("chat-1".into()).or_default();
            for (id, at) in [("turn:t0", 1.0), (id, 2.0)] {
                let message = json!({ "id": id, "role": "user", "blocks": [{ "type": "text", "text": "From Nina" }], "streaming": false, "timestamp": at });
                messages.push(serde_json::from_value(message).expect("a message"));
            }
        });
        assert!(!rt.state.can_offer_retry("chat-1"), "{id}");
        let sent = calls(&rt.state, WsRequestType::SendPrompt).len();
        set(&mut rt, |s| s.retry_last_turn("chat-1"));
        assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), sent, "{id}: it would go as the person's message");
        set(&mut rt, |s| {
            let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
            session.status = SessionStatus::Error;
            session.last_error = Some(Some("Error: agent crashed".into()));
        });
        assert!(!rt.state.can_retry_stopped("chat-1"), "{id}: nor after a crash");
        // The chat can still be opened again, which sends nothing.
        tap(&mut rt, "chat-error-chat-1-retry");
        assert!(rt.state.session.chat.lifecycle_resume_for_test("chat-1").is_some(), "{id}");
        assert!(!rt.state.session.chat.acp.is_retrying_crashed("chat-1"), "{id}");
        assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), sent, "{id}");
    }
}

#[test]
fn an_ordinary_chat_keeps_retry_on_the_notice_after_a_limit() {
    let mut rt = chat();
    set(&mut rt, |s| {
        let message = json!({ "id": "turn:codex-limit-1", "role": "user", "blocks": [{ "type": "text", "text": "Troupe moved this chat. Continue the task." }], "streaming": false, "timestamp": 1.0 });
        s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(serde_json::from_value(message).expect("a message"));
    });
    assert!(rt.state.can_offer_retry("chat-1"));
    assert!(!rt.state.can_only_reopen("chat-1"));
    let sent = calls(&rt.state, WsRequestType::SendPrompt).len();
    set(&mut rt, |s| s.retry_last_turn("chat-1"));
    assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), sent + 1, "the notice goes again");
}

#[test]
fn live_retry_resends_the_turns_prompt_not_a_steer_into_it() {
    let mut rt = chat();
    set(&mut rt, |s| {
        for message in [
            json!({ "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": "build it" }], "streaming": false, "timestamp": 1.0 }),
            json!({ "id": "steer:q1", "role": "user", "blocks": [{ "type": "text", "text": "use staging" }], "streaming": false, "timestamp": 2.0, "steered": true }),
        ] {
            s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(serde_json::from_value(message).expect("a message"));
        }
    });
    let blocks = rt.state.last_user_blocks("chat-1").expect("a prompt to send again");
    assert_eq!(blocks[0]["text"], "build it", "a steer joined the turn, it did not open it");
    set(&mut rt, |s| s.retry_last_turn("chat-1"));
    let sent = calls(&rt.state, WsRequestType::SendPrompt);
    let text = serde_json::to_string(sent.last().expect("the retry was sent")).expect("json");
    assert!(text.contains("build it") && !text.contains("use staging"), "the turn's prompt goes again: {text}");
}

#[test]
fn retry_frames_a_skill_pill_with_its_path_or_stops_when_the_skill_is_gone() {
    let mut rt = chat();
    let token = ui::composer::Pill::Skill { name: "tidy".into(), path: String::new() }.token();
    set(&mut rt, |s| {
        let message = serde_json::from_value(json!({
            "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": format!("run {token}") }], "streaming": false, "timestamp": 1.0
        }))
        .expect("a message");
        s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(message);
    });
    let before = calls(&rt.state, WsRequestType::SendPrompt).len();
    // The agent no longer lists the skill: Retry says so and sends nothing.
    set(&mut rt, |s| s.retry_last_turn("chat-1"));
    assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), before, "nothing goes without the skill's path");
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(toasts, ["Skill 'tidy' is missing a path"]);
    // With the skill listed, the wire carries its path.
    set(&mut rt, |s| {
        let root = s.root_of(&crate::composer::Host::Chat("chat-1".into())).unwrap_or_default();
        let skill = ui::composer::menu::Skill { name: "tidy".into(), description: String::new(), scope: String::new(), path: "/w/tidy/SKILL.md".into() };
        s.session.composer.skills.insert(root, vec![skill]);
    });
    set(&mut rt, |s| s.retry_last_turn("chat-1"));
    let sent = calls(&rt.state, WsRequestType::SendPrompt);
    let text = serde_json::to_string(sent.last().expect("the retry was sent")).expect("json");
    assert!(text.contains("/w/tidy/SKILL.md"), "the skill goes with its path: {text}");
}

/// A restored prompt: its skill chip has no path, the paths its framing named ride beside it.
fn with_restored_skill_prompt(s: &mut State) {
    let token = ui::composer::Pill::Skill { name: "git-worktree".into(), path: String::new() }.token();
    let message = serde_json::from_value(json!({
        "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": token }], "streaming": false, "timestamp": 1.0,
        "wireSkills": [{ "name": "git-worktree", "path": "/w/git-worktree/SKILL.md" }]
    }))
    .expect("a message");
    s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(message);
}

#[test]
fn retrying_a_restored_skill_prompt_sends_its_original_skill_header() {
    let mut rt = chat();
    set(&mut rt, with_restored_skill_prompt);
    // A crashed chat's Retry: the wire it builds frames the skill with the restored path.
    let retry = rt.state.stopped_retry_wire("chat-1", None).expect("a prompt to retry");
    let text = serde_json::to_string(&retry.wire).expect("json");
    assert!(text.contains("# Agent Skills"), "{text}");
    assert!(text.contains("git-worktree: /w/git-worktree/SKILL.md"), "{text}");
    assert!(text.contains("(git-worktree)"), "{text}");
    // A live chat's Retry needs no agent skills list for it, and sends the same header.
    set(&mut rt, |s| s.retry_last_turn("chat-1"));
    let sent = calls(&rt.state, WsRequestType::SendPrompt);
    let text = serde_json::to_string(sent.last().expect("the retry was sent")).expect("json");
    assert!(text.contains("git-worktree: /w/git-worktree/SKILL.md"), "{text}");
    // The retry's own bubble keeps the path, so retrying it again frames the skill again.
    let last = rt.state.session.chat.acp.messages["chat-1"].iter().rev().find(|m| model::acp::subagent_update::is_user_turn(m)).cloned().expect("a user turn");
    assert_eq!(model::acp::queries::wire_skills(&last), [("git-worktree".to_owned(), "/w/git-worktree/SKILL.md".to_owned())]);
}
