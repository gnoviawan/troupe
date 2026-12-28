#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which sessions the host gives the tools for skills: the server list that
//! goes to the agent, through the manager's own ways to open a session.

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::*;
use crate::acp::host_mcp::ENV_SKILLS;

/// An agent that hands over the server list of each session it is to open, and
/// then opens none.
fn agent(acp: &AcpManager, id: &AgentId) -> UnboundedReceiver<Vec<McpServer>> {
    let (sent, received) = unbounded_channel();
    let (command_tx, mut commands) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(command) = commands.recv().await {
            match command {
                AcpCommand::NewSession {
                    mcp_servers, reply, ..
                } => {
                    let _ = sent.send(mcp_servers);
                    let _ = reply.send(Err("no session".to_string()));
                }
                AcpCommand::LoadSession {
                    mcp_servers, reply, ..
                } => {
                    let _ = sent.send(mcp_servers.unwrap_or_default());
                    let _ = reply.send(Err("no session".to_string()));
                }
                AcpCommand::OwnsSession { reply, .. } => {
                    let _ = reply.send(Ok(false));
                }
                AcpCommand::IsTurnActive { reply, .. } => {
                    let _ = reply.send(Ok(false));
                }
                _ => {}
            }
        }
    });
    let mut capabilities = AgentCapabilities::default();
    capabilities.load_session = true;
    let entry = AgentEntry {
        command_tx,
        capabilities,
        stable_namespace: None,
        name: "agent".to_string(),
        config_id: None,
        join_handle: None,
        exit: Default::default(),
        stamp: SpawnStamp::default(),
    };
    acp.agents.lock().insert(id.clone(), entry);
    received
}

fn gives_skill_tools(servers: &[McpServer]) -> bool {
    let Some(McpServer::Stdio(host)) = servers.first() else {
        panic!("the host's own server comes first");
    };
    host.env.iter().any(|var| var.name == ENV_SKILLS)
}

fn a_sub_agent() -> ChildOrigin {
    ChildOrigin {
        root_session_id: "skills-env-chat".to_string(),
        parent_session_id: "skills-env-chat".to_string(),
        parent_dispatch_id: None,
        dispatch_id: "termul-subagent:run-1".to_string(),
        depth: 1,
        auto_approve: false,
        work: Default::default(),
    }
}

#[tokio::test]
async fn only_a_chat_in_a_members_home_gets_the_tools_for_skills() {
    let crew = crate::crew::installed_for_test();
    let member = crate::crew::MemberId::parse("skills-env").unwrap();
    let home = crew.homes().checked_home(&member).unwrap();
    let home = home.to_string_lossy().into_owned();
    let project = tempfile::tempdir().unwrap();
    let project = project.path().to_string_lossy().into_owned();
    let acp = AcpManager::new(vec![]);
    let id = AgentId("skills-env-agent".to_string());
    let mut opened = agent(&acp, &id);

    let of_child = SessionCreationContext {
        ephemeral: true,
        child_origin: Some(a_sub_agent()),
        ..Default::default()
    };
    for (what, cwd, context, expected) in [
        ("a member's", &home, Default::default(), true),
        ("in a project", &project, Default::default(), false),
        ("a member's sub-agent", &home, of_child, false),
    ] {
        let new = acp.new_session_with_context(&id, cwd.clone(), Vec::new(), context);
        assert!(new.await.is_err());
        let servers = opened.recv().await.unwrap();
        assert_eq!(gives_skill_tools(&servers), expected, "{what}");
    }

    for (cwd, expected) in [(&home, true), (&project, false)] {
        let chat = SessionId("skills-env-again".to_string());
        let none = Some(Vec::new());
        let again = acp.load_session(&id, chat, cwd.clone(), Vec::new(), none);
        assert!(again.await.is_err());
        let servers = opened.recv().await.unwrap();
        assert_eq!(gives_skill_tools(&servers), expected, "opened again");
    }
    let chat = SessionId("skills-env-child".to_string());
    let again = acp.load_child_session(&id, chat, home, a_sub_agent());
    assert!(again.await.is_err());
    let servers = opened.recv().await.unwrap();
    assert!(!gives_skill_tools(&servers), "a sub-agent opened again");
}
