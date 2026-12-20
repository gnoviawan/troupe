use serde_json::json;

use super::mcp_list::{checked_ids, usable_ids, McpListError, MAX_CHAT_MCP_SERVER_ID_CHARS};
use super::*;

const SESSION: &str = "session-mcp-1";

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-sessions-mcp-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

async fn open(root: &Path) -> Arc<SessionPersistence> {
    SessionPersistence::open(root.join("store")).await.unwrap()
}

async fn register(persistence: &SessionPersistence, root: &Path) -> SessionMetadata {
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: SESSION.to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap()
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_string()).collect()
}

/// Every `metadata.json` under the store, as text.
fn metadata_files(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![root.join("store")];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.file_name().is_some_and(|name| name == "metadata.json") {
                found.push(fs::read_to_string(&path).unwrap());
            }
        }
    }
    found
}

#[tokio::test]
async fn a_saved_list_survives_a_restart() {
    let root = temp_dir("restart");
    let persistence = open(&root).await;
    register(&persistence, &root).await;
    assert_eq!(persistence.chat_mcp_server_ids(SESSION).unwrap(), None);

    let changed = persistence
        .set_chat_mcp_server_ids(SESSION, Some(ids(&["github", "linear"])))
        .await
        .unwrap();
    assert!(changed);
    let again = persistence
        .set_chat_mcp_server_ids(SESSION, Some(ids(&["github", "linear"])))
        .await
        .unwrap();
    assert!(!again, "the same list is no change");

    persistence.shutdown().await.unwrap();
    let reopened = open(&root).await;
    assert_eq!(
        reopened.chat_mcp_server_ids(SESSION).unwrap(),
        Some(ids(&["github", "linear"]))
    );
    let files = metadata_files(&root);
    assert!(files.iter().any(|text| text.contains("\"mcpServerIds\"")));

    reopened
        .set_chat_mcp_server_ids(SESSION, None)
        .await
        .unwrap();
    assert_eq!(reopened.chat_mcp_server_ids(SESSION).unwrap(), None);
    reopened.shutdown().await.unwrap();
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn an_unknown_chat_is_not_found() {
    let root = temp_dir("unknown");
    let persistence = open(&root).await;
    let result = persistence
        .set_chat_mcp_server_ids("no-such-chat", Some(ids(&["github"])))
        .await;
    assert!(matches!(
        result,
        Err(SessionPersistenceError::SessionNotFound)
    ));
    assert!(matches!(
        persistence.chat_mcp_server_ids("no-such-chat"),
        Err(SessionPersistenceError::SessionNotFound)
    ));
    persistence.shutdown().await.unwrap();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn old_metadata_without_the_field_loads_with_no_list() {
    let old = json!({
        "schemaVersion": 1,
        "storageKey": "k",
        "sessionId": "s",
        "stableAgentNamespace": null,
        "cwd": "/w",
        "title": null,
        "createdAt": 1,
        "lastActivityAt": 2,
        "status": "closed",
        "messageCount": 0,
        "toolCount": 0,
        "lastSeq": 0
    });
    let metadata: SessionMetadata = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(metadata.mcp_server_ids, None);
    let back = serde_json::to_value(&metadata).unwrap();
    assert!(
        back.get("mcpServerIds").is_none(),
        "no list writes no field"
    );
}

#[test]
fn a_damaged_saved_list_is_cut_to_its_usable_ids_on_load() {
    let mut values: Vec<Value> = vec![
        json!(" github "),
        json!(""),
        json!(42),
        json!("x".repeat(MAX_CHAT_MCP_SERVER_ID_CHARS + 1)),
        json!("github"),
    ];
    values.extend((0..100).map(|n| json!(format!("server-{n}"))));
    let stored = json!({
        "schemaVersion": 1,
        "storageKey": "k",
        "sessionId": "s",
        "stableAgentNamespace": null,
        "cwd": "/w",
        "title": null,
        "createdAt": 1,
        "lastActivityAt": 2,
        "status": "closed",
        "messageCount": 0,
        "toolCount": 0,
        "lastSeq": 0,
        "mcpServerIds": values
    });
    let metadata: SessionMetadata = serde_json::from_value(stored).unwrap();
    let loaded = metadata.mcp_server_ids.unwrap();
    assert_eq!(loaded.len(), MAX_CHAT_MCP_SERVER_IDS);
    assert_eq!(loaded[0], "github");
    assert_eq!(loaded[1], "server-0");

    let not_a_list: SessionMetadata = serde_json::from_value(json!({
        "schemaVersion": 1,
        "storageKey": "k",
        "sessionId": "s",
        "stableAgentNamespace": null,
        "cwd": "/w",
        "title": null,
        "createdAt": 1,
        "lastActivityAt": 2,
        "status": "closed",
        "messageCount": 0,
        "toolCount": 0,
        "lastSeq": 0,
        "mcpServerIds": {"github": true}
    }))
    .unwrap();
    assert_eq!(not_a_list.mcp_server_ids, None, "the chat still loads");
}

#[test]
fn a_client_list_is_trimmed_deduplicated_and_bounded() {
    assert_eq!(
        checked_ids(ids(&[" github", "linear", "github "])).unwrap(),
        ids(&["github", "linear"])
    );
    assert_eq!(checked_ids(ids(&["a", "  "])), Err(McpListError::EmptyId));
    let long = "x".repeat(MAX_CHAT_MCP_SERVER_ID_CHARS + 1);
    assert_eq!(
        checked_ids(vec![long]),
        Err(McpListError::IdTooLong(MAX_CHAT_MCP_SERVER_ID_CHARS + 1))
    );
    let at_limit: Vec<String> = (0..MAX_CHAT_MCP_SERVER_IDS)
        .map(|n| format!("s{n}"))
        .collect();
    assert_eq!(
        checked_ids(at_limit.clone()).unwrap().len(),
        MAX_CHAT_MCP_SERVER_IDS
    );
    let mut over = at_limit;
    over.push("one-more".to_string());
    assert_eq!(
        checked_ids(over),
        Err(McpListError::TooMany(MAX_CHAT_MCP_SERVER_IDS + 1))
    );
    // Repeats count against the bound: it is checked before any work.
    let repeated = vec!["gh".to_string(); MAX_CHAT_MCP_SERVER_IDS + 1];
    assert_eq!(
        checked_ids(repeated),
        Err(McpListError::TooMany(MAX_CHAT_MCP_SERVER_IDS + 1))
    );
    assert!(usable_ids(Vec::new()).is_empty());
}
