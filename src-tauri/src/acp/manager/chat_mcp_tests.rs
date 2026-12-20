#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A chat's saved MCP server list: recorded as registry ids when a client
//! opens the chat, resolved from the current list after a restart, gone or
//! disabled ids skipped, inherited by sub-agent children, and no secret on
//! disk.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_client_protocol::schema::v1::{
    AgentCapabilities, EnvVariable, HttpHeader, McpServer, McpServerHttp, McpServerStdio,
};
use parking_lot::Mutex;
use serde_json::{json, Value};

use super::super::{
    AcpCommand, AgentEntry, AgentLaunch, ChildOrigin, SessionReopenOutcome, SpawnStamp,
};
use super::*;
use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};
use crate::automation::mcp::parse_registry;

const SECRET: &str = "chat-mcp-secret-5d2e";
const CHAT: &str = "chat-mcp-1";

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-chat-mcp-{label}-{}-{}",
        std::process::id(),
        crate::acp::session_persistence::now_millis()
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// The host list: a stdio and an http server holding secrets, and a
/// disabled one.
fn host_list() -> Value {
    json!({ "_version": 1, "data": [
        { "id": "gh", "name": "github", "command": "/opt/gh/server", "args": ["--stdio"],
          "env": [{ "name": "GH_TOKEN", "value": SECRET }] },
        { "id": "lin", "name": "linear", "type": "http", "url": "https://mcp.example.test/mcp",
          "headers": [{ "name": "Authorization", "value": format!("Bearer {SECRET}") }] },
        { "id": "off", "enabled": false, "name": "paused", "command": "/opt/paused/server" }
    ]})
}

/// What a client sends: the list's configs (secrets included), the host's
/// own `troupe` server and a project-only server the list does not hold.
fn client_list() -> Vec<McpServer> {
    vec![
        McpServer::Stdio(McpServerStdio::new("troupe", "/usr/bin/troupe-manager")),
        McpServer::Http(
            McpServerHttp::new("linear", "https://mcp.example.test/mcp").headers(vec![
                HttpHeader::new("Authorization", format!("Bearer {SECRET}")),
            ]),
        ),
        McpServer::Stdio(
            McpServerStdio::new("github", "/opt/gh/server")
                .args(vec!["--stdio".to_string()])
                .env(vec![EnvVariable::new("GH_TOKEN", SECRET)]),
        ),
        McpServer::Stdio(McpServerStdio::new("project-only", "/opt/project/server")),
    ]
}

fn names(servers: &[McpServer]) -> Vec<String> {
    servers
        .iter()
        .map(|server| {
            serde_json::to_value(server).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

async fn open(root: &Path) -> Arc<SessionPersistence> {
    SessionPersistence::open(root.join("store")).await.unwrap()
}

async fn register(persistence: &SessionPersistence, root: &Path, session_id: &str) {
    let cwd = root.join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: session_id.to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
}

/// A manager on `persistence` whose host list is the value in `list`.
fn manager(persistence: &Arc<SessionPersistence>, list: Arc<Mutex<Value>>) -> AcpManager {
    let manager = AcpManager::with_persistence(vec![], Arc::clone(persistence));
    manager.set_mcp_registry(Arc::new(move |_| parse_registry(&list.lock())));
    manager
}

/// Every file under the store, as text.
fn store_text(root: &Path) -> String {
    let mut text = String::new();
    let mut stack = vec![root.join("store")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(contents) = std::fs::read_to_string(&path) {
                text.push_str(&contents);
            }
        }
    }
    text
}

fn test_launch() -> AgentLaunch {
    AgentLaunch {
        config: crate::acp::config::AgentConfig {
            config_id: Some("acp-registry:claude-acp".to_string()),
            name: "Claude Agent".to_string(),
            command: "node".to_string(),
            args: Vec::new(),
            env: std::collections::HashMap::new(),
            allow_terminal: false,
        },
        project_id: Some("project-1".to_string()),
        claude: crate::acp::claude_agent::ClaudeLaunchAuth::Account("work".to_string()),
        codex: crate::acp::codex_agent::CodexLaunchAuth::Unmanaged,
        antigravity: crate::acp::antigravity_agent::AntigravityLaunchAuth::Unmanaged,
    }
}

/// An agent that can `session/load` and hands back the MCP list each load
/// sent.
fn install_loading_agent(
    acp: &AcpManager,
    agent_id: &AgentId,
) -> tokio::sync::mpsc::UnboundedReceiver<Option<Vec<McpServer>>> {
    let (sent_tx, sent_rx) = tokio::sync::mpsc::unbounded_channel();
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(command) = command_rx.recv().await {
            match command {
                AcpCommand::LoadSession {
                    mcp_servers, reply, ..
                } => {
                    let _ = sent_tx.send(mcp_servers);
                    let _ = reply.send(Ok(SessionReopenOutcome {
                        modes: None,
                        models: None,
                        config_options: None,
                        answered_by_host: false,
                        recovered_cwd: None,
                    }));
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
    acp.agents.lock().insert(
        agent_id.clone(),
        AgentEntry {
            command_tx,
            capabilities,
            stable_namespace: None,
            name: "loading-agent".to_string(),
            config_id: None,
            join_handle: None,
            exit: Default::default(),
            stamp: SpawnStamp::default(),
        },
    );
    sent_rx
}

#[test]
fn configs_map_back_to_registry_ids_without_the_host_server() {
    let registry = parse_registry(&host_list());
    assert_eq!(
        registry_ids_of(&client_list(), &registry),
        Mapping {
            ids: vec!["lin".to_string(), "gh".to_string()],
            unmatched: 1,
        },
        "the project's own server maps to nothing"
    );
    // The host's OAuth header does not change which server it is.
    let with_oauth = vec![McpServer::Http(
        McpServerHttp::new("linear", "https://mcp.example.test/mcp")
            .headers(vec![HttpHeader::new("authorization", "Bearer oauth")]),
    )];
    assert_eq!(registry_ids_of(&with_oauth, &registry).ids, vec!["lin"]);
    // A name alone never maps: the same name launched elsewhere is another
    // server.
    let moved = vec![McpServer::Stdio(McpServerStdio::new(
        "github",
        "/usr/local/bin/gh",
    ))];
    assert_eq!(
        registry_ids_of(&moved, &registry),
        Mapping {
            ids: Vec::new(),
            unmatched: 1,
        }
    );
    // The disabled entry is not in the enabled list, so it is not saved.
    let paused = vec![McpServer::Stdio(McpServerStdio::new(
        "paused",
        "/opt/paused/server",
    ))];
    assert!(registry_ids_of(&paused, &registry).ids.is_empty());
}

#[test]
fn a_server_maps_to_the_entry_with_its_launch_never_its_name_alone() {
    // An import kept a second `github` at another endpoint as `github-2`.
    let registry = parse_registry(&json!({ "_version": 1, "data": [
        { "id": "gh-a", "name": "github", "type": "http", "url": "https://a.example.test/mcp" },
        { "id": "gh-b", "name": "github-2", "type": "http", "url": "https://b.example.test/mcp" },
        { "id": "twin-1", "name": "twin", "command": "/opt/twin" },
        { "id": "twin-2", "name": "twin-copy", "command": "/opt/twin" }
    ]}));
    let endpoint_b = vec![McpServer::Http(McpServerHttp::new(
        "github",
        "https://b.example.test/mcp",
    ))];
    assert_eq!(registry_ids_of(&endpoint_b, &registry).ids, vec!["gh-b"]);
    // Two entries share a launch: the name picks one, else nothing is saved.
    let named = vec![McpServer::Stdio(McpServerStdio::new(
        "twin-copy",
        "/opt/twin",
    ))];
    assert_eq!(registry_ids_of(&named, &registry).ids, vec!["twin-2"]);
    let ambiguous = vec![McpServer::Stdio(McpServerStdio::new("other", "/opt/twin"))];
    assert_eq!(
        registry_ids_of(&ambiguous, &registry),
        Mapping {
            ids: Vec::new(),
            unmatched: 1,
        }
    );
    // Different credential names are a different server.
    let other_env = vec![McpServer::Stdio(
        McpServerStdio::new("twin", "/opt/twin").env(vec![EnvVariable::new("TOKEN", "x")]),
    )];
    assert!(registry_ids_of(&other_env, &registry).ids.is_empty());
}

#[test]
fn resolving_skips_gone_and_disabled_ids_and_follows_aliases() {
    let mut registry = parse_registry(&host_list());
    registry[0].aliases.push("old-gh".to_string());
    let ids: Vec<String> = ["old-gh", "gone", "off", "lin", "gh"]
        .iter()
        .map(|id| (*id).to_string())
        .collect();
    let (servers, missing) = resolve_ids(&ids, &registry);
    assert_eq!(names(&servers), vec!["github", "linear"]);
    assert_eq!(missing, vec!["gone", "off"]);
}

#[tokio::test]
async fn a_client_list_is_saved_as_ids_and_resolved_after_a_restart() {
    let root = temp_dir("restart");
    let list = Arc::new(Mutex::new(host_list()));
    let persistence = open(&root).await;
    register(&persistence, &root, CHAT).await;
    let acp = manager(&persistence, Arc::clone(&list));

    acp.remember_chat_mcp(CHAT, &client_list()).await;
    assert_eq!(
        acp.chat_mcp_server_ids(CHAT).unwrap(),
        Some(vec!["lin".to_string(), "gh".to_string()])
    );
    let on_disk = store_text(&root);
    assert!(on_disk.contains("\"mcpServerIds\""));
    assert!(!on_disk.contains(SECRET), "no env or header value is saved");
    assert!(!on_disk.contains("/opt/gh/server"), "no config is saved");

    drop(acp);
    persistence.shutdown().await.unwrap();
    let persistence = open(&root).await;
    let acp = manager(&persistence, Arc::clone(&list));
    let resolved = acp.mcp_servers_for_chat(CHAT, None).await.unwrap();
    assert_eq!(names(&resolved), vec!["linear", "github"]);
    let resolved_json = serde_json::to_string(&resolved).unwrap();
    assert!(
        resolved_json.contains(SECRET),
        "the configs come from the host list, secrets included"
    );

    // The user turns GitHub off and deletes Linear: both are skipped.
    *list.lock() = json!({ "_version": 1, "data": [
        { "id": "gh", "enabled": false, "name": "github", "command": "/opt/gh/server" }
    ]});
    assert_eq!(acp.mcp_servers_for_chat(CHAT, None).await, Some(Vec::new()));

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_chat_without_a_saved_list_opens_as_before() {
    let root = temp_dir("none");
    let list = Arc::new(Mutex::new(host_list()));
    let persistence = open(&root).await;
    register(&persistence, &root, CHAT).await;
    let acp = manager(&persistence, list);
    assert_eq!(acp.mcp_servers_for_chat(CHAT, None).await, None);
    assert_eq!(acp.mcp_servers_for_chat("no-record", None).await, None);

    // Servers of which none is in the list keep the saved list as it is.
    acp.set_chat_mcp_server_ids(CHAT, Some(vec!["gh".to_string()]))
        .await
        .unwrap();
    let unknown = vec![McpServer::Stdio(McpServerStdio::new(
        "project-only",
        "/opt/p",
    ))];
    acp.remember_chat_mcp(CHAT, &unknown).await;
    assert_eq!(
        acp.chat_mcp_server_ids(CHAT).unwrap(),
        Some(vec!["gh".to_string()])
    );
    // An empty client list is a choice: the chat runs with none.
    acp.remember_chat_mcp(CHAT, &[]).await;
    assert_eq!(acp.chat_mcp_server_ids(CHAT).unwrap(), Some(Vec::new()));

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_list_that_only_partly_maps_adds_ids_and_drops_none() {
    let root = temp_dir("partial");
    let list = Arc::new(Mutex::new(host_list()));
    let persistence = open(&root).await;
    register(&persistence, &root, CHAT).await;
    let acp = manager(&persistence, list);
    acp.set_chat_mcp_server_ids(CHAT, Some(vec!["gh".to_string(), "renamed".to_string()]))
        .await
        .unwrap();

    // `renamed` is switched off for now, so the client's copy of it maps to
    // nothing; its saved id stays and the mapped one is added.
    let partial = vec![
        McpServer::Http(McpServerHttp::new("linear", "https://mcp.example.test/mcp")),
        McpServer::Stdio(McpServerStdio::new("renamed", "/opt/renamed")),
    ];
    acp.remember_chat_mcp(CHAT, &partial).await;
    assert_eq!(
        acp.chat_mcp_server_ids(CHAT).unwrap(),
        Some(vec![
            "lin".to_string(),
            "gh".to_string(),
            "renamed".to_string()
        ])
    );
    // A list that fully maps is the user's whole choice.
    let complete = vec![McpServer::Http(McpServerHttp::new(
        "linear",
        "https://mcp.example.test/mcp",
    ))];
    acp.remember_chat_mcp(CHAT, &complete).await;
    assert_eq!(
        acp.chat_mcp_server_ids(CHAT).unwrap(),
        Some(vec!["lin".to_string()])
    );

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn an_idempotent_promote_keeps_a_newer_saved_list() {
    let root = temp_dir("promote");
    let list = Arc::new(Mutex::new(host_list()));
    let persistence = open(&root).await;
    register(&persistence, &root, CHAT).await;
    let acp = manager(&persistence, list);
    let agent = AgentId("agent-promote".to_string());
    acp.install_test_agent_with_sessions(agent.clone(), [CHAT.to_string()].into());
    acp.record_agent_launch(&agent, test_launch());
    // The warm chat opened with GitHub; the user then picked Linear.
    let github = vec![McpServer::Stdio(
        McpServerStdio::new("github", "/opt/gh/server")
            .args(vec!["--stdio".to_string()])
            .env(vec![EnvVariable::new("GH_TOKEN", SECRET)]),
    )];
    acp.record_launch_recipe(&agent, CHAT, "/work".to_string(), Some(github), Vec::new());
    acp.set_chat_mcp_server_ids(CHAT, Some(vec!["lin".to_string()]))
        .await
        .unwrap();

    // A retried promote reaches the chat after it became durable.
    acp.promote_session(&agent, SessionId(CHAT.to_string()))
        .await
        .unwrap();
    assert_eq!(
        acp.chat_mcp_server_ids(CHAT).unwrap(),
        Some(vec!["lin".to_string()])
    );

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_sub_agent_child_inherits_its_chats_list() {
    let root = temp_dir("child");
    let list = Arc::new(Mutex::new(host_list()));
    let persistence = open(&root).await;
    register(&persistence, &root, CHAT).await;
    register(&persistence, &root, "chat-mcp-2").await;
    let acp = manager(&persistence, list);
    acp.set_chat_mcp_server_ids(CHAT, Some(vec!["gh".to_string()]))
        .await
        .unwrap();
    let child_agent = AgentId("child-agent".to_string());

    // A direct child of the chat gets the chat's list.
    let direct = acp.mcp_servers_for_child(CHAT, CHAT, &child_agent).await;
    assert_eq!(names(&direct), vec!["github"]);
    // A nested child's parent has no record: the root chat's list.
    let nested = acp
        .mcp_servers_for_child("ephemeral-child", CHAT, &child_agent)
        .await;
    assert_eq!(names(&nested), vec!["github"]);
    // A chat with no saved list gives its children none, as before.
    let none = acp
        .mcp_servers_for_child("chat-mcp-2", "chat-mcp-2", &child_agent)
        .await;
    assert!(none.is_empty());

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_child_of_a_chat_with_no_record_inherits_its_live_list() {
    let acp = AcpManager::new(vec![]);
    let root_agent = AgentId("root-agent".to_string());
    acp.install_test_agent_with_sessions(root_agent.clone(), ["root".to_string()].into());
    acp.record_agent_launch(&root_agent, test_launch());
    let opened = vec![
        McpServer::Stdio(McpServerStdio::new("troupe", "/usr/bin/troupe-manager")),
        McpServer::Stdio(McpServerStdio::new("github", "/opt/gh/server")),
    ];
    acp.record_launch_recipe(
        &root_agent,
        "root",
        "/work".to_string(),
        Some(opened),
        Vec::new(),
    );
    let child_agent = AgentId("child-agent".to_string());

    let inherited = acp
        .mcp_servers_for_child("root", "root", &child_agent)
        .await;
    assert_eq!(
        names(&inherited),
        vec!["github"],
        "the host's server is not passed on"
    );
    let nested = acp
        .mcp_servers_for_child("ephemeral-child", "root", &child_agent)
        .await;
    assert_eq!(names(&nested), vec!["github"]);
}

#[tokio::test]
async fn a_reloaded_child_gets_its_inherited_servers() {
    let root = temp_dir("child-reload");
    let list = Arc::new(Mutex::new(host_list()));
    let persistence = open(&root).await;
    register(&persistence, &root, CHAT).await;
    let acp = manager(&persistence, list);
    acp.set_chat_mcp_server_ids(CHAT, Some(vec!["gh".to_string()]))
        .await
        .unwrap();
    let child_agent = AgentId("child-agent".to_string());
    let mut loaded = install_loading_agent(&acp, &child_agent);

    acp.load_child_session(
        &child_agent,
        SessionId("child-session".to_string()),
        root.join("cwd").to_string_lossy().to_string(),
        ChildOrigin {
            root_session_id: CHAT.to_string(),
            parent_session_id: CHAT.to_string(),
            parent_dispatch_id: None,
            dispatch_id: "termul-subagent:run-1".to_string(),
            depth: 1,
            auto_approve: false,
        },
    )
    .await
    .unwrap();
    let sent = loaded.recv().await.unwrap().unwrap();
    assert_eq!(names(&sent), vec!["troupe", "github"]);

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn the_set_api_checks_bounds_and_unknown_chats() {
    let root = temp_dir("api");
    let persistence = open(&root).await;
    register(&persistence, &root, CHAT).await;
    let acp = manager(&persistence, Arc::new(Mutex::new(host_list())));

    let too_many: Vec<String> = (0..=MAX_CHAT_MCP_SERVER_IDS)
        .map(|n| format!("s{n}"))
        .collect();
    assert!(matches!(
        acp.set_chat_mcp_server_ids(CHAT, Some(too_many)).await,
        Err(ChatMcpError::Invalid(_))
    ));
    assert_eq!(
        acp.set_chat_mcp_server_ids("no-record", Some(Vec::new()))
            .await,
        Err(ChatMcpError::NotFound)
    );
    assert_eq!(
        acp.set_chat_mcp_server_ids(CHAT, Some(vec![" gh ".to_string(), "gh".to_string()]))
            .await,
        Ok(Some(vec!["gh".to_string()]))
    );
    assert_eq!(acp.set_chat_mcp_server_ids(CHAT, None).await, Ok(None));
    assert_eq!(acp.chat_mcp_server_ids(CHAT), Ok(None));

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}
