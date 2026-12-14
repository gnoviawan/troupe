//! A failed launch keeps its chat with Retry (`finalizeChatLaunch`'s catch and
//! `retryFailedLaunch`), as React's `launch.test.ts` and `session-retry-launch.test.ts` have it.

use serde_json::json;

use super::launch_failed::FailedLaunch;
use super::types::SessionStatus;
use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn run(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: false,
    };
    step(state, event, &mut env)
}

fn failed(message: &str, code: Option<&str>) -> FailedLaunch {
    serde_json::from_value(json!({
        "sessionId": "launch-1", "configId": "claude", "cwd": "/work", "projectId": "p1",
        "displayBlocks": [{ "type": "text", "text": "fix the build" }],
        "firstTurn": [{ "type": "text", "text": "wire: fix the build" }],
        "pending": { "modelId": "opus", "configValues": {} },
        "message": message, "code": code,
    }))
    .expect("a failed launch")
}

fn state_with_config() -> State {
    let mut state = State::default();
    state.agent_configs = vec![
        json!({ "id": "claude", "command": "claude-code" })
            .as_object()
            .cloned()
            .unwrap(),
    ];
    state
}

fn text_of(state: &State, id: &str) -> Vec<String> {
    state.messages[id]
        .iter()
        .flat_map(|m| m.blocks.iter())
        .filter_map(|b| b["text"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn a_failed_launch_keeps_the_chat_with_its_prompt_and_the_actionable_text() {
    let mut state = state_with_config();
    let fx = run(
        &mut state,
        Event::FailChatLaunch(failed("ACP_AUTH_REQUIRED: sign in first", None)),
    );
    let session = &state.sessions["launch-1"];
    assert_eq!(session.status, SessionStatus::Error);
    assert!(!session.active_turn && session.open_turn_id.is_none());
    assert_eq!(
        session.last_error.clone().flatten().as_deref(),
        Some("Authentication required: ACP_AUTH_REQUIRED: sign in first")
    );
    assert_eq!(session.rest["launchConfigId"], json!("claude"));
    assert_eq!(
        session.rest["pendingLauncherOptions"],
        json!({ "modelId": "opus", "configValues": {} })
    );
    assert_eq!(
        session.rest["launchFirstTurnBlocks"],
        json!([{ "type": "text", "text": "wire: fix the build" }])
    );
    assert_eq!(
        text_of(&state, "launch-1"),
        vec!["fix the build".to_owned()]
    );
    assert!(
        !state.launching_session_ids.contains_key("launch-1"),
        "the launching mark is gone"
    );
    assert!(state.is_failed_launch("launch-1"));
    assert!(
        fx.iter().any(|e| matches!(e, Effect::Log { .. })),
        "a durable log line records the failure"
    );
}

#[test]
fn a_spawn_failure_reads_as_guidance_for_the_command() {
    let mut state = state_with_config();
    run(
        &mut state,
        Event::FailChatLaunch(failed(
            "spawn claude-code: ENOENT",
            Some("agent_unavailable"),
        )),
    );
    let text = state.sessions["launch-1"]
        .last_error
        .clone()
        .flatten()
        .expect("an error");
    assert_eq!(
        text,
        "Agent unavailable: Could not start \"claude-code\". Check that the binary exists and is on your PATH."
    );
}

#[test]
fn a_quick_launch_keeps_its_kind_and_no_prompt_makes_no_bubble() {
    let mut state = state_with_config();
    let mut launch = failed("boom", None);
    launch.quick = true;
    launch.project_id = None;
    launch.display_blocks = Vec::new();
    run(&mut state, Event::FailChatLaunch(launch));
    assert_eq!(state.sessions["launch-1"].rest["kind"], json!("quick"));
    assert!(state.messages.get("launch-1").is_none_or(Vec::is_empty));
}

#[test]
fn retry_starts_the_chat_again_and_keeps_the_transcript() {
    let mut state = state_with_config();
    run(&mut state, Event::FailChatLaunch(failed("boom", None)));
    run(&mut state, Event::RetryFailedLaunch("launch-1".into()));
    let session = &state.sessions["launch-1"];
    assert_eq!(session.status, SessionStatus::Initializing);
    assert_eq!(session.last_error, Some(None), "the banner is gone");
    assert!(state.launching_session_ids.contains_key("launch-1"));
    assert_eq!(
        text_of(&state, "launch-1"),
        vec!["fix the build".to_owned()]
    );
    assert!(
        !state.is_failed_launch("launch-1"),
        "a chat that is starting offers no Retry"
    );
}

#[test]
fn a_retry_that_fails_again_takes_the_new_text_and_keeps_the_record() {
    let mut state = state_with_config();
    run(&mut state, Event::FailChatLaunch(failed("first", None)));
    run(&mut state, Event::RetryFailedLaunch("launch-1".into()));
    let mut again = failed("second", None);
    again.pending = None;
    again.first_turn = None;
    again.display_blocks = Vec::new();
    run(&mut state, Event::FailChatLaunch(again));
    let session = &state.sessions["launch-1"];
    assert_eq!(session.status, SessionStatus::Error);
    assert_eq!(
        session.last_error.clone().flatten().as_deref(),
        Some("Setup failed: second")
    );
    assert_eq!(
        session.rest["pendingLauncherOptions"],
        json!({ "modelId": "opus", "configValues": {} })
    );
    assert_eq!(text_of(&state, "launch-1").len(), 1, "no second bubble");
}

#[test]
fn retry_reads_the_recorded_launch_back() {
    let mut state = state_with_config();
    run(&mut state, Event::FailChatLaunch(failed("boom", None)));
    let record = state.failed_launch_record("launch-1").expect("a record");
    assert_eq!(record.config_id, "claude");
    assert_eq!(record.cwd.as_deref(), Some("/work"));
    assert_eq!(record.project_id.as_deref(), Some("p1"));
    assert_eq!(
        record.first_turn,
        Some(vec![
            json!({ "type": "text", "text": "wire: fix the build" })
        ])
    );
    assert_eq!(
        record.display,
        Some(vec![json!({ "type": "text", "text": "fix the build" })])
    );
    assert_eq!(
        record.pending,
        Some(json!({ "modelId": "opus", "configValues": {} }))
    );
    assert!(state.failed_launch_record("nope").is_none());
}

#[test]
fn only_a_failed_launch_retries_and_a_cancelled_retry_fails_again() {
    let mut state = state_with_config();
    run(&mut state, Event::RetryFailedLaunch("launch-1".into()));
    assert!(state.sessions.is_empty(), "nothing to retry");
    run(&mut state, Event::FailChatLaunch(failed("boom", None)));
    run(
        &mut state,
        Event::RestampFailedLaunch("launch-1".into(), "never".into()),
    );
    assert_eq!(
        state.sessions["launch-1"]
            .last_error
            .clone()
            .flatten()
            .as_deref(),
        Some("Setup failed: boom"),
        "a failed chat that is not retrying is left alone"
    );
    run(&mut state, Event::RetryFailedLaunch("launch-1".into()));
    run(
        &mut state,
        Event::RestampFailedLaunch("launch-1".into(), "The chat did not start.".into()),
    );
    let session = &state.sessions["launch-1"];
    assert_eq!(session.status, SessionStatus::Error);
    assert_eq!(
        session.last_error.clone().flatten().as_deref(),
        Some("The chat did not start.")
    );
}
