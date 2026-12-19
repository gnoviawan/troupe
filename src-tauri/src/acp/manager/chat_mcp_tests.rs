#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A chat's saved MCP server list: recorded as registry ids when a client
//! opens the chat, resolved from the current list after a restart, gone or
//! disabled ids skipped, inherited by sub-agent children, and no secret on
//! disk.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_client_protocol::schema::v1::{
    EnvVariable, HttpHeader, McpServer, McpServerHttp, McpServerStdio,
};
use parking_lot::Mutex;
use serde_json::{json, Value};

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

#[test]
fn configs_map_back_to_registry_ids_without_the_host_server() {
    let registry = parse_registry(&host_list());
    assert_eq!(
        registry_ids_of(&client_list(), &registry),
        vec!["lin", "gh"]
    );
    // A server renamed nowhere but launched elsewhere still matches its one
    // entry of that name.
    let moved = vec![McpServer::Stdio(McpServerStdio::new(
        "github",
        "/usr/local/bin/gh",
    ))];
    assert_eq!(registry_ids_of(&moved, &registry), vec!["gh"]);
    // The disabled entry is not in the enabled list, so it is not saved.
    let paused = vec![McpServer::Stdio(McpServerStdio::new(
        "paused",
        "/opt/paused/server",
    ))];
    assert!(registry_ids_of(&paused, &registry).is_empty());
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
