#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `create_session` project binding: the host stamps the owning project once.

use super::projects::resolve_session_project;
use super::*;
use crate::web::project_registry::ProjectSummary;

fn summary(id: &str, path: &str, archived: bool) -> ProjectSummary {
    ProjectSummary {
        id: id.to_string(),
        name: format!("Project {id}"),
        color: "blue".to_string(),
        path: Some(path.to_string()),
        is_archived: archived,
        is_default: false,
    }
}

fn registry() -> ProjectRegistry {
    let registry = ProjectRegistry::new();
    registry.set(
        vec![
            summary("p-1", "/work/one", false),
            summary("p-2", "/work/two", false),
            summary("p-old", "/work/old", true),
        ],
        None,
    );
    registry
}

#[test]
fn explicit_registered_project_wins_over_the_cwd_match() {
    let registry = registry();
    assert_eq!(
        resolve_session_project(&registry, Some("p-2"), "/work/one/src"),
        Ok("p-2".to_string())
    );
}

#[test]
fn explicit_archived_project_is_still_registered() {
    let registry = registry();
    assert_eq!(
        resolve_session_project(&registry, Some("p-old"), "/elsewhere"),
        Ok("p-old".to_string())
    );
}

#[test]
fn without_an_explicit_id_the_cwd_selects_the_registry_project() {
    let registry = registry();
    assert_eq!(
        resolve_session_project(&registry, None, "/work/one/src"),
        Ok("p-1".to_string())
    );
    assert_eq!(
        resolve_session_project(&registry, Some("  "), "/work/two"),
        Ok("p-2".to_string())
    );
}

#[test]
fn an_unmatched_cwd_is_stamped_unassigned() {
    let registry = registry();
    assert_eq!(
        resolve_session_project(&registry, None, "/somewhere/else"),
        Ok(crate::acp::session_persistence::UNASSIGNED_PROJECT_ID.to_string())
    );
}

#[test]
fn an_unknown_explicit_id_is_rejected_not_defaulted() {
    let registry = registry();
    assert_eq!(
        resolve_session_project(&registry, Some("ghost"), "/work/one"),
        Err("ghost".to_string())
    );
}

#[tokio::test]
async fn create_session_with_an_unknown_project_replies_not_found_before_touching_the_agent() {
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(registry());
    let reply = projects::handle_create_session(
        "r1".to_string(),
        &json!({"agentId": "a-1", "cwd": "/work/one", "projectId": "ghost"}),
        &acp,
        &registry,
        None,
    )
    .await;

    assert!(!reply.ok);
    assert_eq!(reply.err.unwrap().code, "not_found");
}

#[tokio::test]
async fn create_session_refuses_a_cwd_outside_every_project() {
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(registry());
    let reply = projects::handle_create_session(
        "r1".to_string(),
        &json!({"agentId": "a-1", "cwd": "/tmp"}),
        &acp,
        &registry,
        None,
    )
    .await;
    assert!(!reply.ok);
    let err = reply.err.unwrap();
    assert_eq!(err.code, "unsupported");
    assert!(
        err.message.contains("registered project"),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn create_session_refuses_the_quick_chat_root_and_a_chat_folder() {
    let root = tempfile::tempdir().unwrap();
    let _guard = crate::acp::quick_chat::set_quick_chat_root_for_test(root.path());
    std::fs::create_dir_all(root.path()).unwrap();
    let chat = root.path().join("chat-1");
    std::fs::create_dir(&chat).unwrap();
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(registry());
    for cwd in [
        root.path().to_string_lossy().to_string(),
        chat.to_string_lossy().to_string(),
    ] {
        let reply = projects::handle_create_session(
            "r1".to_string(),
            &json!({"agentId": "a-1", "cwd": cwd, "projectId": "p-1"}),
            &acp,
            &registry,
            None,
        )
        .await;
        assert!(!reply.ok, "{cwd}");
        let err = reply.err.unwrap();
        assert_eq!(err.code, "unsupported");
        assert!(
            err.message.contains("quick chats"),
            "{}: {}",
            cwd,
            err.message
        );
    }
}

#[tokio::test]
async fn create_session_with_a_registered_project_reaches_the_agent() {
    // The no-op manager has no agent, so a request that passes project
    // resolution fails later with the unknown-agent error (the project
    // refusal is `project '<id>' not found`).
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(registry());
    let reply = projects::handle_create_session(
        "r1".to_string(),
        &json!({"agentId": "a-1", "cwd": "/work/one", "projectId": "p-2"}),
        &acp,
        &registry,
        None,
    )
    .await;

    assert!(!reply.ok);
    let message = reply.err.unwrap().message;
    assert!(message.starts_with("unknown agent"), "{message}");
}

#[tokio::test]
async fn add_project_refuses_the_reserved_unassigned_id() {
    let relay = Arc::new(WsRelaySink::new());
    let registry = Arc::new(ProjectRegistry::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let (tx, _rx) = super::tests::test_outbound();
    let env = super::tests::test_env(
        &acp,
        &relay,
        &registry,
        &tx,
        &Arc::new(Subscriptions::default()),
    );
    let reply = projects::handle_add_project(
        "r1".to_string(),
        &json!({
            "id": crate::acp::session_persistence::UNASSIGNED_PROJECT_ID,
            "name": "x",
            "path": "/work/one",
            "color": "blue"
        }),
        &env,
    )
    .await;

    assert!(!reply.ok);
    assert_eq!(reply.err.unwrap().code, "unsupported");
    assert!(registry.snapshot().projects.is_empty());
}

#[test]
fn a_renderer_fed_project_with_the_reserved_id_is_never_registered() {
    let registry = ProjectRegistry::new();
    registry.set(
        vec![
            summary(
                crate::acp::session_persistence::UNASSIGNED_PROJECT_ID,
                "/work/one",
                false,
            ),
            summary("p-1", "/work/two", false),
        ],
        None,
    );
    assert!(!registry.contains(crate::acp::session_persistence::UNASSIGNED_PROJECT_ID));
    assert!(registry.contains("p-1"));
}

#[tokio::test]
async fn post_projects_refuses_the_reserved_unassigned_id() {
    use axum::Json;
    use axum::extract::{ConnectInfo, State};
    use axum::response::IntoResponse;

    let state = super::tests::ws_test_app_state();
    let registry = state.registry.clone();
    let response = crate::web::projects_api::create_project(
        State(state),
        ConnectInfo("127.0.0.1:1".parse().unwrap()),
        Json(
            serde_json::from_value(json!({
                "id": crate::acp::session_persistence::UNASSIGNED_PROJECT_ID,
                "name": "x",
                "path": "/work/one",
                "color": "blue"
            }))
            .unwrap(),
        ),
    )
    .await
    .into_response();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(body["success"], json!(false));
    assert_eq!(body["code"], json!("VALIDATION_ERROR"));
    assert!(!registry.contains(crate::acp::session_persistence::UNASSIGNED_PROJECT_ID));
}

#[test]
fn a_default_naming_the_reserved_id_is_not_kept() {
    let registry = ProjectRegistry::new();
    registry.set(
        vec![summary("p-1", "/work/one", false)],
        Some(crate::acp::session_persistence::UNASSIGNED_PROJECT_ID.to_string()),
    );
    assert_eq!(registry.snapshot().default_project_id, None);
}

#[test]
fn upserting_the_reserved_id_never_registers_it() {
    let registry = ProjectRegistry::new();
    registry.upsert(summary(
        crate::acp::session_persistence::UNASSIGNED_PROJECT_ID,
        "/work/one",
        false,
    ));
    assert!(!registry.contains(crate::acp::session_persistence::UNASSIGNED_PROJECT_ID));
}

/// Add and remove publish the registry as it is AFTER the mutation, so a
/// watcher's delta is the list it should hold.
#[tokio::test]
async fn add_and_remove_project_publish_the_post_mutation_list_to_watchers() {
    let relay = Arc::new(WsRelaySink::new());
    let registry = Arc::new(ProjectRegistry::new());
    let (out, mut rx) = outbound_channel(16, 15);
    relay
        .watches()
        .subscribe(crate::web::watch::WatchKind::Projects, "", &out, || {
            json!(null)
        })
        .expect("watch");
    let _state = rx.try_recv().expect("full-state frame");
    let acp = Arc::new(AcpManager::new(vec![]));
    let (tx, _tx_rx) = super::tests::test_outbound();
    let env = super::tests::test_env(
        &acp,
        &relay,
        &registry,
        &tx,
        &Arc::new(Subscriptions::default()),
    );
    let dir = std::env::temp_dir().join(format!("termul-pub-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();

    let added = projects::handle_add_project(
        "r1".to_string(),
        &json!({"id": "p-new", "name": "New", "path": dir.display().to_string(), "color": "blue"}),
        &env,
    )
    .await;
    assert!(added.ok, "{:?}", added.err);
    let removed =
        projects::handle_remove_project("r2".to_string(), &json!({"projectId": "p-new"}), &env)
            .await;
    assert!(removed.ok, "{:?}", removed.err);

    let mut lists = Vec::new();
    while let Ok(Outbound::Watch(frame)) = rx.try_recv() {
        let delta = frame.delta_value().expect("delta");
        lists.push(delta["projects"].as_array().expect("projects").len());
    }
    assert_eq!(
        lists,
        vec![1, 0],
        "the delta after add holds the project, after remove it does not"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Update publishes the registry as it is after the change (a rename shows in
/// the watcher's list).
#[tokio::test]
async fn update_project_publishes_the_renamed_list_to_watchers() {
    let relay = Arc::new(WsRelaySink::new());
    let registry = Arc::new(registry());
    let (out, mut rx) = outbound_channel(16, 15);
    relay
        .watches()
        .subscribe(crate::web::watch::WatchKind::Projects, "", &out, || {
            json!(null)
        })
        .expect("watch");
    let _state = rx.try_recv().expect("full-state frame");
    let acp = Arc::new(AcpManager::new(vec![]));
    let (tx, _tx_rx) = super::tests::test_outbound();
    let env = super::tests::test_env(
        &acp,
        &relay,
        &registry,
        &tx,
        &Arc::new(Subscriptions::default()),
    );

    let reply = projects::handle_update_project(
        "r1".to_string(),
        &json!({"projectId": "p-1", "name": "Renamed"}),
        &env,
    )
    .await;
    assert!(reply.ok, "{:?}", reply.err);

    let Ok(Outbound::Watch(frame)) = rx.try_recv() else {
        panic!("expected a projects delta");
    };
    let delta = frame.delta_value().expect("delta");
    let renamed = delta["projects"]
        .as_array()
        .expect("projects")
        .iter()
        .find(|p| p["id"] == "p-1")
        .expect("p-1 in the list");
    assert_eq!(renamed["name"], "Renamed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_session_asks_before_claude_applies_a_folders_settings() {
    use crate::acp::manager::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};
    let Some(python) = find_python() else {
        assert_eq!(std::env::var(SKIP_ENV).as_deref(), Ok("1"), "needs python3");
        return;
    };
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    std::fs::create_dir_all(path("work/.claude")).unwrap();
    std::fs::write(path("work/.claude/settings.json"), r#"{"apiKeyHelper":"x"}"#).unwrap();
    std::fs::write(
        path("claude-agent-acp.py"),
        r#"
import json, sys
n = 0
for line in sys.stdin:
    m = json.loads(line)
    n += 1
    r = {}
    if m.get("method") == "initialize":
        r = {"protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}
    elif m.get("method") == "session/new":
        open(sys.argv[1], "a").write(json.dumps(m["params"]) + "\n")
        r = {"sessionId": "s%d" % n}
    if "id" in m:
        print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
"#,
    )
    .unwrap();
    let acp = Arc::new(AcpManager::new(vec![]));
    let env = ["HOME", "USERPROFILE", "CLAUDE_CONFIG_DIR"]
        .map(|name| (name.to_string(), path("home")))
        .into();
    let agent = acp
        .spawn(AgentConfig {
            config_id: None,
            name: "mock-claude".into(),
            command: python.into(),
            args: vec!["-u".into(), path("claude-agent-acp.py"), path("journal")],
            env,
            allow_terminal: false,
        })
        .await
        .unwrap()
        .agent_id;
    let registry = Arc::new(ProjectRegistry::new());
    registry.set(vec![summary("p-1", &path("work"), false)], None);
    let create = |extra: Value| {
        let mut payload = json!({ "agentId": agent.0, "cwd": path("work") });
        payload.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let (acp, registry) = (acp.clone(), registry.clone());
        async move { projects::handle_create_session("r".into(), &payload, &acp, &registry, None).await }
    };
    let warm = create(json!({ "ephemeral": true, "promotable": true, "askFolderTrust": true })).await;
    assert_eq!(warm.payload.unwrap()["folderTrustPending"], true);
    let refused = create(json!({ "askFolderTrust": true })).await.err.unwrap();
    assert!(refused.message.starts_with("Workspace Trust Required: Claude"), "{}", refused.message);
    assert!(create(json!({})).await.ok, "a client that cannot ask is not refused");
    assert!(create(json!({ "trustWorkspace": true, "askFolderTrust": true })).await.ok);
    let warm = create(json!({ "ephemeral": true, "promotable": true, "askFolderTrust": true })).await;
    assert!(warm.payload.unwrap().get("folderTrustPending").is_none());
    let sent: Vec<Value> = std::fs::read_to_string(path("journal"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["_meta"]["claudeCode"]["options"]["settingSources"].clone())
        .collect();
    assert_eq!(sent, [json!(["user"]), Value::Null, Value::Null, Value::Null]);
    let _ = acp.kill(&agent).await;
}
