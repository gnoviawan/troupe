use agent_client_protocol::JsonRpcMessage as _;
use serde_json::json;

use super::*;
use crate::acp::codex_agent::CodexLaunchAuth;

fn config(id: &str) -> AgentConfig {
    AgentConfig {
        config_id: Some(id.to_string()),
        name: "Agent".into(),
        command: "node".into(),
        args: vec![],
        env: Default::default(),
        allow_terminal: false,
    }
}

#[test]
fn both_method_names_parse() {
    let params = json!({ "state": "authenticated" });
    for method in [METHOD, LEGACY_METHOD] {
        let update = AuthStatusUpdate::parse_message(method, &params).unwrap();
        assert_eq!(update.method(), method);
    }
    assert!(AuthStatusUpdate::parse_message("quota/status_update", &params).is_err());
}

#[tokio::test]
async fn only_the_managed_codex_agent_drops_the_cached_login() {
    let root = tempfile::tempdir().unwrap();
    let (codex, probe) = CodexAgentService::with_counted_logins_for_test(root.path());
    let codex = Arc::new(codex);
    codex.accounts_snapshot().await.unwrap();
    let agent = AgentId::new();
    codex.note_live_agent(&agent, &CodexLaunchAuth::Account("default".into()));
    let update =
        AuthStatusUpdate::parse_message(METHOD, &json!({ "state": "unauthenticated" })).unwrap();

    AuthStatusWatch::new(&config("my-codex"), &codex, &agent).deliver(&update);
    codex.accounts_snapshot().await.unwrap();
    assert_eq!(probe.probes(), 1);

    AuthStatusWatch::new(&config(CODEX_ACP_CONFIG_ID), &codex, &agent).deliver(&update);
    codex.accounts_snapshot().await.unwrap();
    assert_eq!(probe.probes(), 2);
}
