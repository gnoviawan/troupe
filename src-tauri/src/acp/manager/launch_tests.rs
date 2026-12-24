use std::collections::HashMap;
use std::sync::Arc;

use agent_client_protocol::schema::v1::{McpServer, McpServerStdio};

use super::AgentLaunch;
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};
use crate::acp::AcpManager;
use crate::web::permissions::PermissionRendezvous;
use crate::web::sink::{AcpEvent, EventSink, WsRelaySink};

fn launch() -> AgentLaunch {
    AgentLaunch {
        config: AgentConfig {
            config_id: Some("acp-registry:claude-acp".to_string()),
            name: "Claude Agent".to_string(),
            command: "node".to_string(),
            args: Vec::new(),
            env: HashMap::new(),
            allow_terminal: false,
        },
        project_id: Some("proj-1".to_string()),
        claude: ClaudeLaunchAuth::Account("work".to_string()),
        codex: crate::acp::codex_agent::CodexLaunchAuth::Unmanaged,
        antigravity: crate::acp::antigravity_agent::AntigravityLaunchAuth::Unmanaged,
    }
}

fn server(name: &str) -> McpServer {
    McpServer::Stdio(McpServerStdio::new(name.to_string(), "/bin/true"))
}

fn recipe_servers(manager: &AcpManager, session: &str) -> Option<Vec<String>> {
    let recipe = manager.launch_recipe(&SessionId(session.to_string()))?;
    Some(
        recipe
            .mcp_servers
            .unwrap_or_default()
            .iter()
            .map(|server| match server {
                McpServer::Stdio(stdio) => stdio.name.clone(),
                _ => "other".to_string(),
            })
            .collect(),
    )
}

#[tokio::test]
async fn a_reopen_without_an_mcp_list_keeps_the_last_one() {
    let manager = AcpManager::new(vec![]);
    let agent = AgentId("agent-1".to_string());
    let _sent = manager.install_test_agent_with_resume(agent.clone(), ["s1".to_string()].into());
    manager.record_agent_launch(&agent, launch());

    let reopen = |servers: Option<Vec<McpServer>>| {
        manager.resume_session(
            &agent,
            SessionId("s1".to_string()),
            "/work".to_string(),
            Vec::new(),
            servers,
        )
    };
    reopen(Some(vec![server("docs")])).await.unwrap();
    reopen(None).await.unwrap();
    assert_eq!(
        recipe_servers(&manager, "s1"),
        Some(vec!["docs".to_string()])
    );

    reopen(Some(vec![server("search")])).await.unwrap();
    assert_eq!(
        recipe_servers(&manager, "s1"),
        Some(vec!["search".to_string()])
    );
}

#[tokio::test]
async fn closing_a_chat_forgets_its_recipe_but_closing_an_agent_it_left_does_not() {
    let manager = AcpManager::new(vec![]);
    let agent = AgentId("agent-1".to_string());
    manager.install_test_agent_with_closable_sessions(agent.clone(), vec!["s1".to_string()], true);
    manager.record_agent_launch(&agent, launch());
    manager.record_launch_recipe(&agent, "s1", "/work".to_string(), None, Vec::new());

    let left = AgentId("agent-it-left".to_string());
    let _ = manager
        .close_session(&left, SessionId("s1".to_string()))
        .await;
    assert_eq!(
        manager
            .launch_recipe(&SessionId("s1".to_string()))
            .map(|recipe| recipe.agent_id),
        Some(agent.clone())
    );

    manager
        .close_session(&agent, SessionId("s1".to_string()))
        .await
        .unwrap();
    assert!(manager
        .launch_recipe(&SessionId("s1".to_string()))
        .is_none());
}

/// A client can close the old agent's copy after reopening the chat elsewhere. The new agent
/// keeps its approvals; closing the chat on the new agent drops them (#3485).
#[tokio::test]
async fn closing_the_copy_of_an_agent_the_chat_left_keeps_the_new_agents_approvals() {
    let relay = Arc::new(WsRelaySink::new());
    let manager = Arc::new(AcpManager::new(vec![
        Arc::clone(&relay) as Arc<dyn EventSink>
    ]));
    let approvals = Arc::new(PermissionRendezvous::new(Arc::clone(&manager)));
    relay.set_rendezvous(Arc::clone(&approvals));
    let [old, new] = ["old", "new"].map(|id| AgentId(id.to_string()));
    for agent in [&old, &new] {
        let sessions = vec!["s1".to_string()];
        manager.install_test_agent_with_closable_sessions(agent.clone(), sessions, true);
        manager.record_agent_launch(agent, launch());
        manager.record_launch_recipe(agent, "s1", "/work".to_string(), None, Vec::new());
    }
    relay.record_user_prompt(
        "s1",
        serde_json::json!({"agentId": "new", "sessionId": "s1"}),
    );
    relay.emit(&AcpEvent {
        sid: Some("s1".to_string()),
        type_: "acp:permission_request",
        payload: serde_json::json!({
            "agentId": "new", "sessionId": "s1", "requestId": "perm-new",
            "toolCall": {"toolCallId": "tc-1"}, "options": [{"optionId": "allow"}],
        }),
    });

    let session = || SessionId("s1".to_string());
    manager.close_session(&old, session()).await.unwrap();
    assert!(approvals.is_outstanding("perm-new"));
    manager.close_session(&new, session()).await.unwrap();
    assert!(!approvals.is_outstanding("perm-new"));
}

#[tokio::test]
async fn a_chat_has_moved_only_to_another_live_agent() {
    let manager = AcpManager::new(vec![]);
    let [here, gone] = ["here", "gone"].map(|id| AgentId(id.to_string()));
    assert!(!manager.chat_moved_from("s1", &gone), "nobody holds it");
    manager.install_test_agent_with_closable_sessions(here.clone(), Vec::new(), true);
    manager.record_agent_launch(&here, launch());
    manager.record_launch_recipe(&here, "s1", "/work".to_string(), None, Vec::new());
    assert!(manager.chat_moved_from("s1", &gone));
    assert!(!manager.chat_moved_from("s1", &here));
    manager.agents.lock().remove(&here);
    assert!(!manager.chat_moved_from("s1", &gone), "its holder died");
}

/// The history writer belongs to the agent that reopened the chat last (#3485).
#[tokio::test]
async fn closing_a_copy_leaves_the_history_writer_of_the_agent_that_holds_the_chat() {
    let root = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence::open(root.path().join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: "s1".to_string(),
            cwd: root.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    persistence
        .reopen_writer_for("s1", Some("new"))
        .await
        .unwrap();
    for (agent, installed) in [("old", true), ("new", false)] {
        let agent = AgentId(agent.to_string());
        super::super::gates::finalize_closed_session_if_durable(
            Some(&persistence),
            &agent,
            "s1",
            false,
        )
        .await
        .unwrap();
        let healthy = persistence.ensure_writer_healthy("s1");
        assert_eq!(healthy.is_ok(), installed, "closed by {agent}: {healthy:?}");
    }
    persistence.shutdown().await.unwrap();
}
