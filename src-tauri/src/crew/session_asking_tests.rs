#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::acp::config::AgentConfig;
use crate::acp::manager::real_loop_tests::{find_python, MOCK_AGENT, TIMEOUT_TEST_LOCK};
use crate::acp::manager::{ChildOrigin, SessionCreationContext};

/// What a sub-agent hears that is to work for `turn`, on the registry agent
/// `kind` that starts in and offers `modes`.
async fn asks_in(python: &str, kind: &str, modes: &str, turn: &str) -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("mock_agent.py");
    std::fs::write(&script, MOCK_AGENT).unwrap();
    let acp = AcpManager::new(vec![]);
    let spawned = acp
        .spawn(AgentConfig {
            config_id: None,
            name: "mock-agent".to_string(),
            command: python.to_string(),
            args: vec!["-u".to_string(), script.to_string_lossy().into_owned()],
            env: [("MOCK_MODES".to_string(), modes.to_string())].into(),
            allow_terminal: false,
        })
        .await
        .expect("the agent starts");
    let agent = spawned.agent_id;
    acp.set_test_agent_kind(&agent, kind);
    let work = WorkTurn::new(Some(turn.to_string()));
    let origin = ChildOrigin {
        root_session_id: "chat".to_string(),
        parent_session_id: "chat".to_string(),
        parent_dispatch_id: None,
        dispatch_id: "termul-subagent:helper".to_string(),
        depth: 1,
        auto_approve: false,
        work: work.clone(),
    };
    let context = SessionCreationContext {
        ephemeral: true,
        child_origin: Some(origin),
        ..SessionCreationContext::default()
    };
    let home = dir.path().to_string_lossy().into_owned();
    let session = acp.new_session_with_context(&agent, home, vec![], context);
    let session = session.await.expect("the session opens").session_id;
    let asks = ask_first(&acp, &agent, &session, &work).await;
    let _ = acp.kill(&agent).await;
    asks
}

/// A group takes the mode that asks most. In work nobody asked for, the name of
/// a mode proves nothing, and the host has to know the agent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sub_agent_in_work_begun_alone_needs_a_mode_that_is_known_to_ask() {
    let Some(python) = find_python() else {
        return;
    };
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let claude = "acp-registry:claude-acp";
    let copilot = "acp-registry:github-copilot-cli";
    for (kind, modes, is_known) in [
        (claude, "acceptEdits;default,acceptEdits", true),
        (claude, "acceptEdits;acceptEdits", false),
        (claude, "", false),
        (copilot, "agent;agent,plan", false),
        ("house-agent", "ask;ask", false),
        ("house-agent", "", false),
    ] {
        let group = asks_in(python, kind, modes, "crew-lost").await;
        assert_eq!(group, Ok(()), "{kind} {modes}");
        let alone = asks_in(python, kind, modes, "idea-one-self").await;
        assert_eq!(alone.is_ok(), is_known, "{kind} {modes}: {alone:?}");
        if let Err(why) = alone {
            assert!(why.contains("does not know a mode"), "{why}");
        }
    }
}
