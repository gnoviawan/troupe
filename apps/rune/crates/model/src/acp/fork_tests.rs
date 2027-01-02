use serde_json::{Value, json};

use super::fork::ForkSupport;
use super::types::SessionStatus;
use super::{Effect, Env, Event, OpenHistoryRequest, State, step};
use crate::Ids;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

fn run(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, event, &mut env)
}

fn take(fx: &[Effect], wanted: impl Fn(&Effect) -> bool) -> Effect {
    fx.iter().find(|e| wanted(e)).cloned().unwrap_or_else(|| panic!("missing effect in {fx:?}"))
}

fn toast(fx: &[Effect]) -> Option<String> {
    fx.iter().find_map(|e| match e {
        Effect::Toast { level, detail, .. } if level == "error" => detail.clone(),
        _ => None,
    })
}

fn caps() -> Value {
    json!({ "loadSession": true, "sessionCapabilities": { "resume": {} },
        "_meta": { "troupeSessions": { "codex": true, "read": true, "fork": true, "forkAtTurn": true } } })
}

fn message(id: &str, role: &str, seq: u32) -> Value {
    json!({ "id": id, "role": role, "seq": seq, "timestamp": 1, "streaming": false,
        "blocks": [{ "type": "text", "text": format!("text {seq}") }] })
}

fn state(status: &str) -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["sessions"] = json!({ "s1": { "id": "s1", "agentId": "a1", "status": status, "title": null,
        "activeTurn": false, "openTurnId": null, "lastError": null, "cwd": "/work", "projectId": "p1" } });
    value["messages"] = json!({ "s1": [
        message("switch-splice:s0:turn:t0", "user", 0), message("turn:t1", "user", 1),
        message("r1", "agent", 2), message("turn:t2", "user", 3), message("r2", "agent", 4)] });
    value["sessionIndex"] = json!([{ "id": "s1", "agentId": "a1", "agentConfigId": "codex", "cwd": "/work", "projectId": "p1" }]);
    value["agents"] = json!({ "a1": { "id": "a1", "capabilities": caps() } });
    value["agentStatus"] = json!({ "a1": "connected" });
    value["configToLiveAgent"] = json!({ "codex\u{0}/work": "a1" });
    value["agentConfigs"] = json!([{ "id": "codex", "name": "Codex", "command": "codex-acp", "args": [] }]);
    serde_json::from_value(value).expect("a state")
}

fn fork(at: Option<&str>) -> Event {
    Event::ForkChat("s1".into(), at.map(str::to_owned), None)
}

fn is_fork(e: &Effect) -> bool {
    matches!(e, Effect::ForkSession { .. })
}

#[test]
fn only_an_agent_that_forks_offers_it() {
    let mut s = state("active");
    assert_eq!(s.fork_support("s1"), ForkSupport { whole: true, at_turn: true });
    assert!(s.offers_fork_at("s1", "r1"));
    assert!(!s.offers_fork_at("s1", "switch-splice:s0:turn:t0"), "an earlier session's turn");
    s.sessions.get_mut("s1").unwrap().active_turn = true;
    assert!(s.offers_fork_at("s1", "r1") && !s.offers_fork_at("s1", "r2"), "not the running turn");
    s.agents.insert("a1".into(), json!({ "capabilities": { "loadSession": true } }));
    assert_eq!(s.fork_support("s1"), ForkSupport::default());
    assert!(!s.may_continue_fresh("a1"));
}

#[test]
fn a_fork_at_a_turn_opens_the_new_chat() {
    let mut s = state("active");
    let sent = take(&run(&mut s, fork(Some("r1"))), is_fork);
    assert!(matches!(&sent, Effect::ForkSession { agent_id, after_turn: Some(t), .. } if agent_id == "a1" && t == "turn:t1"));
    assert!(s.is_forking("s1"));
    assert!(run(&mut s, fork(None)).is_empty(), "one fork at a time");
    let reply = json!({ "sessionId": "s2", "ownAccount": true,
        "session": { "sessionId": "s2", "projectId": "p1", "stableAgentNamespace": "config:codex", "title": "x (fork)" } });
    let fx = run(&mut s, Event::AgentCommandDone(sent, reply));
    take(&fx, |e| matches!(e, Effect::ChatForked { from, session_id, .. } if from == "s1" && session_id == "s2"));
    assert!(!s.is_forking("s1"));
    assert!(s.book.own_account_chats.contains("s2"));
}

#[test]
fn a_failed_fork_says_why() {
    let mut s = state("active");
    let sent = take(&run(&mut s, fork(None)), is_fork);
    let fx = run(&mut s, Event::AgentCommandFailed(sent, "nope".into(), Some("unsupported".into())));
    assert_eq!(toast(&fx).as_deref(), Some("nope"));
    assert!(!s.is_forking("s1"));
    assert!(toast(&run(&mut s, fork(Some("gone")))).is_some());
}

#[test]
fn a_fork_starts_an_agent_when_none_runs() {
    let mut s = state("closed");
    s.agent_status.insert("a1".into(), json!("disconnected"));
    s.config_to_live_agent.clear();
    let spawn = take(&run(&mut s, fork(None)), |e| matches!(e, Effect::SpawnAgent { .. }));
    let fx = run(&mut s, Event::AgentCommandDone(spawn, json!({ "agentId": "a2", "capabilities": caps() })));
    take(&fx, |e| matches!(e, Effect::ForkSession { agent_id, after_turn: None, .. } if agent_id == "a2"));
}

fn payload(id: &str, messages: Value) -> Value {
    json!({ "metadata": { "id": id, "agentId": "a1", "agentConfigId": "codex", "cwd": "/work", "projectId": "p1", "lastSeq": 2 },
        "messages": messages, "toolCalls": [] })
}

fn read(e: &Effect) -> bool {
    matches!(e, Effect::ReadSessionPayload { .. } | Effect::ReloadSessionPayload { .. })
}

/// Answer the calls of an open until its resume.
fn until_resume(s: &mut State, mut fx: Vec<Effect>, id: &str, body: &Value) -> Effect {
    for _ in 0..8 {
        let next = take(&fx, |e| read(e) || matches!(e, Effect::ListHostAgents { .. } | Effect::SpawnAgent { .. } | Effect::ResumeSession { .. }));
        fx = match next {
            Effect::ResumeSession { .. } => return next,
            Effect::ListHostAgents { .. } => {
                let owner = json!([{ "id": "a1", "configId": "codex", "capabilities": caps(), "ownsSession": [id] }]);
                run(s, Event::AgentCommandDone(next, owner))
            }
            Effect::SpawnAgent { .. } => run(s, Event::AgentCommandDone(next, json!({ "agentId": "a1", "capabilities": caps() }))),
            _ => run(s, Event::SessionPayloadRead(next, Ok(Some(body.clone())))),
        };
    }
    panic!("no resume: {fx:?}")
}

fn reopen(s: &mut State) -> Effect {
    let fx = run(s, Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, 7)));
    until_resume(s, fx, "s1", &payload("s1", json!([message("turn:t1", "user", 1), message("r1", "agent", 2)])))
}

#[test]
fn a_continued_chat_moves_to_its_fresh_session() {
    let mut s = state("closed");
    s.book.open_chat_tabs.insert("s1".into());
    let resume = reopen(&mut s);
    assert!(s.may_continue_fresh("a1"));
    run(&mut s, Event::SendPrompt("s1".into(), "queued".into()));
    let fx = run(&mut s, Event::AgentCommandDone(resume, json!({ "continuedIn": { "newSessionId": "s2", "configId": "codex" } })));
    let mut next = payload("s2", json!([]));
    next["metadata"]["continuedFrom"] = json!("s1");
    let resume = until_resume(&mut s, fx, "s2", &next);
    assert!(matches!(&resume, Effect::ResumeSession { session_id, .. } if session_id == "s2"));
    let fx = run(&mut s, Event::AgentCommandDone(resume, json!({})));
    take(&fx, |e| matches!(e, Effect::RemapChatTab { from, to } if from == "s1" && to == "s2"));
    take(&fx, |e| matches!(e, Effect::DispatchPrompt { session_id, .. } if session_id == "s2"));
    take(&fx, |e| matches!(e, Effect::ActionResolved { request: 7, .. }));
    assert_eq!(s.sessions["s2"].status, SessionStatus::Active);
    assert!(s.messages["s2"][0].id.ends_with("turn:t1"), "the old transcript stays in front");
}

#[test]
fn a_provider_mismatch_offers_a_fork() {
    let mut s = state("closed");
    let resume = reopen(&mut s);
    let fx = run(&mut s, Event::AgentCommandFailed(resume, "Other provider.".into(), Some("ACP_MODEL_PROVIDER_MISMATCH".into())));
    assert!(!fx.iter().any(|e| matches!(e, Effect::LoadSession { .. })));
    assert_eq!(s.provider_mismatch("s1"), Some("Other provider."));
    run(&mut s, Event::MarkResumeFailed("s1".into(), "could not reconnect".into()));
    assert_eq!(s.provider_mismatch("s1"), Some("Other provider."));
    let resume = reopen(&mut s);
    run(&mut s, Event::AgentCommandDone(resume, json!({})));
    assert_eq!(s.provider_mismatch("s1"), None);
}

#[test]
fn a_busy_thread_is_shown_without_a_load() {
    let mut s = state("closed");
    let resume = reopen(&mut s);
    let fx = run(&mut s, Event::AgentCommandFailed(resume, "In use, session not found".into(), Some("ACP_THREAD_ACTIVE_WRITER".into())));
    assert!(!fx.iter().any(|e| matches!(e, Effect::LoadSession { .. })));
    assert_eq!(s.sessions["s1"].last_error, Some(Some("Resume failed: In use, session not found".into())));
    assert_eq!(s.provider_mismatch("s1"), None);
}

#[test]
fn only_one_shot_creates_are_marked() {
    let mut s = state("closed");
    s.selected_agent_config_id = Some("codex".into());
    let create = |e: &Effect| matches!(e, Effect::NewSession { .. });
    let once = take(&run(&mut s, Event::GenerateCommitMessage("/work".into(), "diff".into(), 4)), create);
    assert!(s.creates_one_shot(&once));
    let warm = serde_json::from_value(json!({ "createSession": ["a1", "/work", [], "p1", { "ephemeral": true, "backendEphemeral": true }] })).expect("an event");
    let warm = take(&run(&mut s, warm), create);
    assert!(!s.creates_one_shot(&warm));
}

fn continued() -> Value {
    json!({ "continuedIn": { "newSessionId": "s2", "configId": "codex" } })
}

#[test]
fn a_continuation_that_fails_does_not_reopen_the_old_session() {
    let mut s = state("closed");
    let resume = reopen(&mut s);
    let fx = run(&mut s, Event::AgentCommandDone(resume, continued()));
    let resume = until_resume(&mut s, fx, "s2", &payload("s2", json!([])));
    let fx = run(&mut s, Event::AgentCommandFailed(resume, "boom".into(), None));
    assert!(!fx.iter().any(|e| matches!(e, Effect::ResumeSession { .. } | Effect::ListHostAgents { .. })));
    take(&fx, |e| matches!(e, Effect::ActionRejected { request: Some(7), .. }));
    assert!(!s.history_opening("s1"));
}

#[test]
fn a_retry_sends_its_prompt_to_the_fresh_session() {
    let mut s = state("closed");
    let fx = run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    let resume = until_resume(&mut s, fx, "s1", &payload("s1", json!([message("turn:t1", "user", 1)])));
    let fx = run(&mut s, Event::AgentCommandDone(resume, continued()));
    let resume = until_resume(&mut s, fx, "s2", &payload("s2", json!([])));
    let fx = run(&mut s, Event::AgentCommandDone(resume, json!({})));
    let sent = take(&fx, |e| matches!(e, Effect::DispatchPrompt { .. }));
    assert!(matches!(&sent, Effect::DispatchPrompt { session_id, blocks, .. } if session_id == "s2" && blocks[0]["text"] == "text 1"));
    assert!(s.suppress_queue_flush.is_empty());
    assert!(!s.is_retrying_crashed("s1") && !s.is_retrying_crashed("s2"));
}

#[test]
fn a_chat_only_the_app_lists_can_be_forked() {
    let mut s = state("closed");
    assert!(!s.fork_support("other").whole);
    assert!(s.fork_support_listed("other", || Some("codex".into())).whole);
    let listed = super::fork::Listed { config_id: Some("codex".into()), cwd: Some("/work".into()), project_id: None };
    let fx = run(&mut s, Event::ForkChat("other".into(), None, Some(listed)));
    take(&fx, |e| matches!(e, Effect::ForkSession { agent_id, session_id, .. } if agent_id == "a1" && session_id == "other"));
}

#[test]
fn a_reopened_chat_keeps_its_config_for_a_later_fork() {
    let mut s = state("closed");
    s.session_index.clear();
    let resume = reopen(&mut s);
    run(&mut s, Event::AgentCommandDone(resume, json!({})));
    s.agents.clear();
    s.agent_status.clear();
    s.config_to_live_agent.clear();
    take(&run(&mut s, fork(None)), |e| matches!(e, Effect::SpawnAgent { .. }));
}
