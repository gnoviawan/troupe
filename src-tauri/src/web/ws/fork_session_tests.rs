use super::super::commands::execute_request;
use super::super::tests::{test_env, test_outbound};
use super::*;
use crate::acp::claude_limit::real_loop_tests::PROJECT;
use crate::acp::session_fork::tests::{chat, host, requests};
use crate::web::command_ledger::{lookup_created, Settled};
use crate::web::project_registry::ProjectSummary;

fn projects(archived: bool, path: &str) -> Vec<ProjectSummary> {
    vec![ProjectSummary {
        id: PROJECT.into(),
        name: "One".into(),
        color: "blue".into(),
        path: Some(path.into()),
        is_archived: archived,
        is_default: false,
    }]
}

async fn send(env: &HandlerEnv, command: Option<&str>, payload: Value) -> WsReply {
    let mut wire = json!({ "id": "r", "type": "fork_session", "payload": payload });
    if let Some(command) = command {
        wire["command_id"] = json!(command);
    }
    execute_request(serde_json::from_value(wire).unwrap(), env).await
}

fn code(reply: WsReply) -> String {
    reply.err.expect("a refusal").code.to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resent_fork_makes_one_chat() {
    let Some(host) = host().await else { return };
    let (_, source) = chat(&host, "", &["one", "two"]).await;
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let mut env = test_env(
        &host.acp,
        &host.relay,
        &registry,
        &tx,
        &Arc::new(Subscriptions::default()),
    );
    let payload = json!({ "sessionId": source.0, "beforeMessageId": "turn:two" });

    assert_eq!(
        code(send(&env, None, payload.clone()).await),
        "invalid_command_id"
    );
    assert_eq!(
        code(send(&env, Some("c1"), payload.clone()).await),
        "unsupported"
    );
    env.history_mode = HistoryMode::Server;
    assert_eq!(
        code(send(&env, Some("c2"), json!({ "cwd": "/" })).await),
        "unsupported"
    );
    assert_eq!(
        code(send(&env, Some("c3"), payload.clone()).await),
        "not_found"
    );
    registry.set(projects(true, &host.cwd()), None);
    assert_eq!(
        code(send(&env, Some("c4"), payload.clone()).await),
        "unsupported"
    );
    registry.set(projects(false, &host.cwd()), None);
    assert!(requests(&host, "session/fork").is_empty());

    let reply = send(&env, Some("c5"), payload.clone()).await;
    assert!(reply.ok, "{reply:?}");
    let entry = reply.payload.unwrap();
    assert_eq!(entry["projectId"], PROJECT);
    assert_eq!(entry["messageCount"], 2);
    let again = send(&env, Some("c5"), payload).await;
    assert_eq!(again.payload.unwrap(), entry);
    assert_eq!(requests(&host, "session/fork").len(), 1);

    let found = lookup_created("fork_session", "c5", &host.acp, &host.relay).await;
    assert!(
        matches!(found, Some(Settled::Accepted { payload: Some(found), .. }) if found == entry)
    );
    host.acp.kill_all().await;
}

#[test]
fn each_failure_has_its_code() {
    let of = |error| code(refusal("r".into(), error));
    assert_eq!(of(ForkError::NotFound("x")), "not_found");
    assert_eq!(of(ForkError::Refused("x")), "unsupported");
    assert_eq!(of(ForkError::Busy("x")), "FORK_BUSY");
    assert_eq!(of(ForkError::Failed("x")), "FORK_FAILED");
    assert_eq!(code(leaving("r".into())), "project_busy");
}
