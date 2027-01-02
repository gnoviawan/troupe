use agent_client_protocol::v1::schema::{ContentChunk, McpServer, McpServerStdio, SessionUpdate};
use serde_json::json;

use super::*;
use crate::acp::config::AgentConfig;
use crate::acp::vendor::opencode::{live, Launch};
use crate::acp::vendor::{Adapter, Setup};

fn text(words: &str) -> ContentBlock {
    ContentBlock::Text(TextContent::new(words))
}

fn opencode(agent: &str) -> (DriverState, Adapter) {
    let config = AgentConfig {
        config_id: Some("acp-registry:opencode".into()),
        name: "OpenCode".into(),
        command: "opencode".into(),
        args: vec!["acp".into()],
        env: Default::default(),
        allow_terminal: false,
    };
    let launch = Launch {
        agent_id: agent.into(),
        ..Default::default()
    };
    let mut server = McpServer::Stdio(McpServerStdio::new("OpenCode", "opencode"));
    let mut adapter = Setup::of(&config, false, false)
        .unwrap()
        .with_launch(launch)
        .start(&mut server);
    adapter.host_sent(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {} }));
    adapter.agent_sent(json!({ "jsonrpc": "2.0", "id": 0, "result": {
        "protocolVersion": 1, "agentCapabilities": {},
        "agentInfo": { "name": "OpenCode", "version": "2.7.0" } } }));
    let mut state = DriverState::default();
    state.opencode_mut().set(live(agent));
    assert!(state.opencode().on());
    (state, adapter)
}

fn work(state: &mut DriverState) {
    let chunk = SessionUpdate::AgentMessageChunk(ContentChunk::new(text("working")));
    state
        .unprompted()
        .note("s", &chunk, tokio::time::Instant::now());
}

#[test]
fn work_outside_a_turn_takes_a_steer_only_on_opencode() {
    let mut other = DriverState::default();
    work(&mut other);
    assert!(!other.opencode_steers_unprompted("s"));

    let (mut state, _adapter) = opencode("prompt-steer-test");
    assert!(!state.opencode_steers_unprompted("s"));
    work(&mut state);
    assert!(state.opencode_steers_unprompted("s"));
    // A turn that is being cancelled stays closed to steers.
    let _turn = state.try_begin_turn("s").unwrap();
    assert!(!state.opencode_steers_unprompted("s"));
}

#[test]
fn the_note_waits_behind_a_command_that_follows_context() {
    let (mut state, _adapter) = opencode("prompt-brief-test");
    state.note_opened("s", Told::Nothing);
    let guard = "<<<TERMUL_READ_ONLY_GUARD>>>\nRead only.\n<<<END_TERMUL_READ_ONLY_GUARD>>>";
    let marked: ContentBlock = serde_json::from_value(
        json!({ "type": "text", "text": "ctx", "_meta": { CONTEXT_META: true } }),
    )
    .unwrap();
    for lead in [
        text(guard),
        text("# Conversation handoff\n\nSummary"),
        marked,
    ] {
        let mut content = vec![lead, text("/review")];
        assert_eq!(state.brief_prompt("s", &mut content, false), None);
        assert_eq!(content.len(), 2);
    }
    let mut content = vec![text(guard), text("Fix it")];
    assert!(state.brief_prompt("s", &mut content, false).is_some());
}

#[test]
fn a_changed_setting_sends_the_whole_note() {
    let (mut state, _adapter) = opencode("prompt-whole-test");
    state.note_opened("s", Told::Contract { cards: false });
    let mut content = vec![text("Fix it")];
    assert_eq!(state.brief_prompt("s", &mut content, false), None);
    assert_eq!(
        state.brief_prompt("s", &mut content, true),
        Some(Told::Contract { cards: true })
    );
    assert_eq!(content[1], text(&note(Told::Nothing, true).unwrap()));
}
