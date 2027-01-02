use serde_json::json;

use super::super::auth_cancel::tests::MockCodex;
use super::*;

const KEY: &str = "gw-test-not-real";

fn config(id: Option<&str>, command: &str, args: &[&str]) -> AgentConfig {
    AgentConfig {
        config_id: id.map(str::to_string),
        name: "agent".into(),
        command: command.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

fn gateway(url: &str) -> Option<AuthCredential> {
    Some(AuthCredential::Gateway(GatewayAuthInput {
        base_url: url.into(),
        api_key: Some(KEY.into()),
    }))
}

fn capabilities(agent: &AgentId) -> Value {
    let request = InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(client::client_capabilities(false));
    advertise(agent, initialize_message(&request, true).unwrap()).params["clientCapabilities"]
        .clone()
}

#[test]
fn codex_is_known_by_its_config_or_its_package() {
    assert!(is_codex_acp(&config(Some(CODEX_ACP_CONFIG_ID), "x", &[])));
    assert!(is_codex_acp(&config(
        None,
        "npx",
        &["-y", "@agentclientprotocol/codex-acp@2.18.0"]
    )));
    assert!(is_codex_acp(&config(None, "/bin/codex-acp", &[])));
    assert!(!is_codex_acp(&config(
        Some("acp-registry:claude-acp"),
        "claude-agent-acp",
        &[]
    )));
}

#[test]
fn only_codex_gets_the_meta_gateway_capability() {
    let pinned: Value = serde_json::from_str(include_str!("ask_rules_capabilities.json")).unwrap();
    let manager = Arc::new(Mutex::new(HashMap::new()));
    let agent = AgentId::new();
    let other = attach(&agent, &config(Some("other"), "other", &[]), &manager);
    assert_eq!(capabilities(&agent), pinned);
    drop(other);

    let codex = attach(
        &agent,
        &config(Some(CODEX_ACP_CONFIG_ID), "x", &[]),
        &manager,
    );
    let mut expected = pinned.clone();
    expected["auth"]["_meta"] = json!({ "gateway": true });
    assert_eq!(capabilities(&agent), expected);
    drop(codex);
    assert!(!is_codex(&agent));
}

async fn spawn(acp: &AcpManager, config: AgentConfig) -> AgentId {
    acp.spawn(config).await.unwrap().agent_id
}

#[tokio::test]
async fn a_gateway_is_given_to_later_starts_of_the_same_config_and_home() {
    let Some(mock) = MockCodex::new() else { return };
    let acp = AcpManager::new(Vec::new());
    let codex = || mock.config(CODEX_ACP_CONFIG_ID, &[]);
    let first = acp.spawn(codex()).await.unwrap();
    assert!(first.auth_methods.iter().any(|m| m.id == METHOD));
    acp.authenticate(&first.agent_id, METHOD.into(), gateway("https://gw.test"))
        .await
        .unwrap();
    acp.kill(&first.agent_id).await.unwrap();

    let other_home = spawn(
        &acp,
        mock.config(CODEX_ACP_CONFIG_ID, &[("CODEX_HOME", "/elsewhere")]),
    )
    .await;
    let mut custom = mock.config("custom", &[]);
    custom.args.push("codex-acp".into());
    let other_config = spawn(&acp, custom).await;
    let other_manager = AcpManager::new(Vec::new());
    let elsewhere = spawn(&other_manager, codex()).await;
    assert_eq!(mock.received("authenticate").len(), 1);

    let second = spawn(&acp, codex()).await;
    let sent = mock.received("authenticate");
    assert_eq!(sent.len(), 2, "restored before the spawn answers");
    assert!(sent[0]["params"] == sent[1]["params"], "the same gateway");

    // Another method replaces it.
    acp.authenticate(&second, "now".into(), None).await.unwrap();
    let third = spawn(&acp, codex()).await;
    assert_eq!(mock.received("authenticate").len(), 3);

    // So does a sign-out.
    acp.authenticate(&third, METHOD.into(), gateway("https://gw.test"))
        .await
        .unwrap();
    acp.logout(&third).await.unwrap();
    let fourth = spawn(&acp, codex()).await;
    assert_eq!(mock.received("authenticate").len(), 4);

    for agent in [other_home, other_config, second, third, fourth] {
        acp.kill(&agent).await.unwrap();
    }
    other_manager.kill(&elsewhere).await.unwrap();
}

#[tokio::test]
async fn a_refused_gateway_is_forgotten_and_the_agent_still_starts() {
    let Some(mock) = MockCodex::new() else { return };
    let acp = AcpManager::new(Vec::new());
    let first = spawn(&acp, mock.config(CODEX_ACP_CONFIG_ID, &[])).await;
    acp.authenticate(&first, METHOD.into(), gateway("https://gw.test"))
        .await
        .unwrap();
    let refusing = || mock.config(CODEX_ACP_CONFIG_ID, &[("MOCK_REFUSE", "https://gw.test")]);
    let second = spawn(&acp, refusing()).await;
    let third = spawn(&acp, refusing()).await;
    assert_eq!(mock.received("authenticate").len(), 2);
    for agent in [first, second, third] {
        acp.kill(&agent).await.unwrap();
    }
}

#[tokio::test]
async fn other_agents_keep_their_gateway_to_one_process() {
    let Some(mock) = MockCodex::new() else { return };
    let acp = AcpManager::new(Vec::new());
    let first = acp.spawn(mock.config("other", &[])).await.unwrap();
    assert!(!first.auth_methods.iter().any(|m| m.id == METHOD));
    acp.authenticate(&first.agent_id, METHOD.into(), gateway("https://gw.test"))
        .await
        .unwrap();
    let second = spawn(&acp, mock.config("other", &[])).await;
    assert_eq!(mock.received("authenticate").len(), 1);
    acp.kill(&first.agent_id).await.unwrap();
    acp.kill(&second).await.unwrap();
}

/// Against a real codex-acp: `TROUPE_TEST_CODEX_ACP=/path/to/codex-acp cargo
/// test --lib real_codex -- --ignored`.
#[tokio::test]
#[ignore = "needs TROUPE_TEST_CODEX_ACP"]
async fn real_codex_takes_the_gateway_and_the_cancel() {
    let bin = std::env::var("TROUPE_TEST_CODEX_ACP").expect("TROUPE_TEST_CODEX_ACP");
    let home = tempfile::tempdir().unwrap();
    let mut codex = config(Some(CODEX_ACP_CONFIG_ID), &bin, &[]);
    codex
        .env
        .insert("CODEX_HOME".into(), home.path().to_string_lossy().into());
    let cwd = home.path().to_string_lossy().into_owned();
    let acp = Arc::new(AcpManager::new(Vec::new()));

    let first = acp.spawn(codex.clone()).await.unwrap();
    assert!(first.auth_methods.iter().any(|m| m.id == METHOD));
    let refused = acp.new_session(&first.agent_id, cwd.clone(), vec![]).await;
    assert!(refused.is_err(), "signed out");

    let (manager, agent) = (acp.clone(), first.agent_id.clone());
    let auth = tokio::spawn(async move {
        manager
            .authenticate(&agent, "chat-gpt-device-code".into(), None)
            .await
    });
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(acp.cancel_authenticate(&first.agent_id));
    let ended = tokio::time::timeout(Duration::from_secs(4), auth).await;
    assert_eq!(
        ended.expect("codex answers the cancel").unwrap(),
        Err(AUTH_CANCELLED.to_string())
    );

    acp.authenticate(
        &first.agent_id,
        METHOD.into(),
        gateway("http://127.0.0.1:9/v1"),
    )
    .await
    .unwrap();
    acp.kill(&first.agent_id).await.unwrap();

    let second = spawn(&acp, codex.clone()).await;
    acp.new_session(&second, cwd.clone(), vec![])
        .await
        .expect("the remembered gateway signs the new process in");
    acp.logout(&second).await.unwrap();
    acp.kill(&second).await.unwrap();

    let third = spawn(&acp, codex).await;
    assert!(acp.new_session(&third, cwd, vec![]).await.is_err());
    acp.kill(&third).await.unwrap();
}
