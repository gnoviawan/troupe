use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::bundled::tests::{executable, standalone};
use super::super::{ClaudeRuntimeProbe, ClaudeUsageProbe, InMemoryClaudeCredentialStore};
use super::*;
use crate::acp::claude_accounts::usage::ClaudeUsageStatus;

#[derive(Default)]
struct Recorder {
    host: HashMap<String, String>,
    kinds: parking_lot::Mutex<Vec<InstallKind>>,
    scopes: parking_lot::Mutex<Vec<ProbeScope>>,
}

#[async_trait::async_trait]
impl ClaudeRuntimeProbe for Recorder {
    async fn ensure_supported(&self) -> Result<(), String> {
        Ok(())
    }
    async fn ensure_launchable(&self, kind: InstallKind, _: Option<&str>) -> Result<(), String> {
        self.kinds.lock().push(kind);
        Ok(())
    }
    async fn cli_authentication_status(&self, _: Option<&Path>) -> Result<Option<bool>, String> {
        Ok(Some(true))
    }
    async fn launch_authentication_status(
        &self,
        scope: &ProbeScope,
    ) -> Result<Option<bool>, String> {
        self.scopes.lock().push(scope.clone());
        Ok(Some(true))
    }
    fn host_env(&self) -> HashMap<String, String> {
        self.host.clone()
    }
}

struct Host {
    root: tempfile::TempDir,
    service: ClaudeAgentService,
    accounts: Arc<ClaudeAccountStore>,
    probe: Arc<Recorder>,
}

impl Host {
    fn new(host_env: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let probe = Arc::new(Recorder {
            host: host_env
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
            ..Default::default()
        });
        let accounts = Arc::new(ClaudeAccountStore::new(
            root.path(),
            root.path().join("shared"),
        ));
        let mut service = ClaudeAgentService::with_adapters(
            Arc::new(InMemoryClaudeCredentialStore::default()),
            Some(root.path().join("installs")),
            probe.clone(),
        );
        service.set_accounts_for_test(Arc::clone(&accounts));
        Self {
            root,
            service,
            accounts,
            probe,
        }
    }

    fn installs(&self) -> PathBuf {
        self.root.path().join("installs")
    }

    fn npm(&self) -> AgentConfig {
        let package = self
            .installs()
            .join("claude-acp/node_modules/@agentclientprotocol/claude-agent-acp");
        executable(
            &package.join("package.json"),
            r#"{"name":"@agentclientprotocol/claude-agent-acp","version":"0.120.1","bin":{"claude-agent-acp":"index.js"}}"#,
        );
        let entry = executable(&package.join("index.js"), "");
        config("node", vec![entry.to_string_lossy().into_owned()])
    }

    async fn launch(&self, config: &mut AgentConfig) -> ClaudeLaunchAuth {
        self.service
            .prepare_managed_launch(config, Some("p"), &LaunchChat::None)
            .await
            .unwrap()
    }

    fn link(&self) -> PathBuf {
        let work = self.accounts.add("Work").unwrap();
        self.accounts
            .set_project_account("p", Some(&work.id), None)
            .unwrap();
        self.accounts.config_dir(&work.id).unwrap()
    }
}

fn config(command: &str, args: Vec<String>) -> AgentConfig {
    AgentConfig {
        config_id: Some("acp-registry:claude-acp".into()),
        name: "Claude".into(),
        command: command.into(),
        args,
        env: HashMap::new(),
        allow_terminal: false,
    }
}

#[tokio::test]
async fn the_probe_runs_with_the_launch_env_and_executable() {
    let h = Host::new(&[]);
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = std::env::var(home_var).unwrap();
    let mut config = h.npm();
    config
        .env
        .insert("ANTHROPIC_AUTH_TOKEN".into(), format!("${{{home_var}}}"));
    config
        .env
        .insert(CLAUDE_CODE_EXECUTABLE_ENV.into(), format!("${home_var}/cc"));
    config.env.insert("ANTHROPIC_API_KEY".into(), "k".into());
    assert_eq!(h.launch(&mut config).await, ClaudeLaunchAuth::Fixed);
    let scope = h.probe.scopes.lock()[0].clone();
    assert_eq!(scope.env["ANTHROPIC_AUTH_TOKEN"], home);
    assert!(!scope.env.contains_key("ANTHROPIC_API_KEY"));
    assert_eq!(scope.executable, Some(format!("{home}/cc")));
    assert_eq!(scope.strip, StripScope::Default);
    assert_eq!(config.env[STRIP_CLAUDE_CREDENTIALS], "default");
}

#[tokio::test]
async fn an_inherited_credential_fixes_only_the_default_account() {
    let h = Host::new(&[("CLAUDE_CODE_OAUTH_TOKEN", "t")]);
    let mut config = h.npm();
    assert_eq!(h.launch(&mut config).await, ClaudeLaunchAuth::Fixed);

    let dir = h.link();
    let mut config = h.npm();
    config
        .env
        .insert("CLAUDE_CODE_OAUTH_TOKEN".into(), "project".into());
    assert!(matches!(
        h.launch(&mut config).await,
        ClaudeLaunchAuth::Account(_)
    ));
    let scope = h.probe.scopes.lock()[1].clone();
    assert_eq!(scope.config_dir, Some(dir));
    assert_eq!(scope.strip, StripScope::Linked);
    assert!(scope.env.is_empty());
    assert_eq!(config.env[STRIP_CLAUDE_CREDENTIALS], "linked");
}

#[tokio::test]
async fn a_client_cannot_choose_the_markers() {
    let h = Host::new(&[]);
    let mut config = h.npm();
    config.env.insert(CLAUDE_API_KEY_LAUNCH.into(), "1".into());
    config
        .env
        .insert(STRIP_CLAUDE_CREDENTIALS.into(), "linked".into());
    h.launch(&mut config).await;
    assert!(!config.env.contains_key(CLAUDE_API_KEY_LAUNCH));
    assert_eq!(config.env[STRIP_CLAUDE_CREDENTIALS], "default");
}

#[tokio::test]
async fn api_key_mode_pins_node_to_the_host_path() {
    let h = Host::new(&[]);
    h.service.save_api_key("key".into()).unwrap();
    h.service.set_auth_mode(ClaudeAuthMode::ApiKey).unwrap();
    let mut config = h.npm();
    assert_eq!(pinned_node(&config), None);
    h.launch(&mut config).await;
    let path = crate::acp::config::runtime_resolution_path();
    let expected = crate::acp::config::resolve_runtime_executable("node", &path);
    assert_eq!(pinned_node(&config).map(PathBuf::from), expected);
    #[cfg(unix)]
    if let Some(expected) = expected {
        // Even a PATH that got in later does not choose the node.
        let shim = tempfile::tempdir().unwrap();
        executable(&shim.path().join("node"), "#!/bin/sh\n");
        config
            .env
            .insert("PATH".into(), shim.path().to_string_lossy().into_owned());
        let agent_client_protocol::v1::schema::McpServer::Stdio(stdio) = config.to_mcp_server(None)
        else {
            panic!("stdio");
        };
        assert_eq!(stdio.command, expected);
    }
}

#[tokio::test]
async fn the_standalone_install_is_managed_in_both_modes() {
    let h = Host::new(&[]);
    let command = standalone(&h.installs(), "cli");
    let mut launch = config(command.to_str().unwrap(), Vec::new());
    assert_eq!(
        h.launch(&mut launch).await,
        ClaudeLaunchAuth::Account("default".into())
    );
    assert_eq!(h.probe.kinds.lock().as_slice(), &[InstallKind::Standalone]);

    h.service.save_api_key("key".into()).unwrap();
    h.service.set_auth_mode(ClaudeAuthMode::ApiKey).unwrap();
    let mut launch = config(command.to_str().unwrap(), Vec::new());
    assert_eq!(h.launch(&mut launch).await, ClaudeLaunchAuth::Fixed);
    assert_eq!(launch.env["ANTHROPIC_API_KEY"], "key");

    let mut other = config(command.to_str().unwrap(), Vec::new());
    other.config_id = Some("custom".into());
    assert_eq!(h.launch(&mut other).await, ClaudeLaunchAuth::Unmanaged);
    assert!(other.env.is_empty());
}

struct NoPlan(Option<bool>);

#[async_trait::async_trait]
impl ClaudeUsageProbe for NoPlan {
    async fn probe(&self, _: Option<&Path>) -> Result<String, String> {
        Ok(r#"{"subscription_type":null,"rate_limits_available":false,"rate_limits":null}"#.into())
    }
    async fn logged_in(&self, _: Option<&Path>) -> Option<bool> {
        self.0
    }
}

#[tokio::test]
async fn usage_of_a_login_without_a_plan_is_unavailable() {
    for (login, status) in [
        (Some(true), ClaudeUsageStatus::Unavailable),
        (Some(false), ClaudeUsageStatus::SignedOut),
    ] {
        let mut h = Host::new(&[]);
        h.service.set_usage_probe_for_test(Arc::new(NoPlan(login)));
        let usage = h.service.accounts_usage(false).await.unwrap();
        assert_eq!(usage[0].status, status);
    }
}

#[tokio::test]
async fn usage_degrades_on_the_standalone_install() {
    let h = Host::new(&[]);
    standalone(&h.installs(), "cli");
    let usage = h.service.accounts_usage(false).await.unwrap();
    assert_eq!(usage[0].status, ClaudeUsageStatus::Unavailable);
    assert!(usage[0].message.is_some());
}

/// A stand-in CLI that is signed in only with `ANTHROPIC_AUTH_TOKEN=good`.
#[cfg(unix)]
const FAKE_CLI: &str = r#"#!/bin/sh
if [ -n "$ANTHROPIC_API_KEY" ]; then exit 7; fi
echo "$2" >> "$0.calls"
if [ "$ANTHROPIC_AUTH_TOKEN" = good ]; then
  echo '{"loggedIn":true,"authMethod":"oauth_token","apiProvider":"firstParty"}'; exit 0
fi
echo '{"loggedIn":false,"authMethod":"none","apiProvider":"firstParty"}'; exit 1
"#;

#[cfg(unix)]
#[tokio::test]
async fn the_system_probe_uses_the_bundled_cli_and_the_scope() {
    let h = Host::new(&[]);
    let installs = h.installs();
    let path = super::super::bundled::tests::npm_cli_path(&bundled::agent_dir(&installs));
    let cli = executable(&path, FAKE_CLI);
    let probe = super::super::SystemClaudeRuntimeProbe {
        install_root: Some(installs.clone()),
    };
    let dir = h.link();
    let mut scope = ProbeScope::of_account(Some(&dir));
    scope
        .env
        .insert("ANTHROPIC_AUTH_TOKEN".into(), "good".into());
    scope.env.insert("ANTHROPIC_API_KEY".into(), "k".into());
    assert_eq!(
        probe.launch_authentication_status(&scope).await,
        Ok(Some(false)),
        "a linked scope strips the token"
    );
    scope.strip = StripScope::Default;
    assert_eq!(
        probe.launch_authentication_status(&scope).await,
        Ok(Some(true))
    );

    let named = executable(&h.root.path().join("named"), "#!/bin/sh\nexit 0\n");
    let mut scope = ProbeScope::of_account(Some(&dir));
    scope.executable = Some(named.to_string_lossy().into_owned());
    assert_eq!(
        probe.launch_authentication_status(&scope).await,
        Ok(Some(true))
    );

    assert_eq!(
        super::super::cli::json_login_state(Some(&installs), Some(&dir)).await,
        Some(false)
    );
    let id = dir.file_name().unwrap().to_str().unwrap().to_string();
    h.service.login_account(&id).await.unwrap_err();
    h.service.remove_account(&id).await.unwrap();
    let calls = std::fs::read_to_string(format!("{}.calls", cli.display())).unwrap();
    assert!(calls.ends_with("status\nlogin\nlogout\n"), "{calls}");
}

/// Installs the real adapter (npm, or the standalone build when `PATH` has no
/// Node.js) and checks auth with fake credentials. Run with an empty `HOME`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "downloads the real Claude Agent ACP"]
async fn live_install_and_auth_with_the_real_adapter() {
    use crate::acp::oneshot::{OneShotRequest, OneShotSession};
    let root = tempfile::tempdir().unwrap();
    let catalog = crate::acp::AcpCatalogService::open(root.path().join("catalog"))
        .await
        .unwrap();
    let installs = root.path().join("acp-registry-binaries");
    let installer = crate::acp::AcpInstallService::open(installs.clone(), catalog)
        .await
        .unwrap();
    let outcome = installer.install_by_id("claude-acp").await.unwrap();
    println!("installed: {} {:?}", outcome.command, outcome.args);
    assert!(bundled::bundled_cli(&installs).is_some());

    let mut service = ClaudeAgentService::system(installs.clone());
    service.credentials = Arc::new(InMemoryClaudeCredentialStore::default());
    let status = service.setup_status().await.unwrap();
    assert!(status.cli_installed);
    assert_eq!(status.cli_authenticated, Some(false));

    let mut launch = config(&outcome.command, outcome.args.clone());
    let error = service
        .prepare_managed_launch(&mut launch, None, &LaunchChat::None)
        .await
        .unwrap_err();
    println!("signed out: {error}");
    assert!(crate::acp::claude_accounts::strip_signed_out_tag(&error).is_some());
    let usage = service.accounts_usage(false).await.unwrap();
    println!(
        "usage signed out: {:?} {:?}",
        usage[0].status, usage[0].message
    );

    launch
        .env
        .insert("CLAUDE_CODE_OAUTH_TOKEN".into(), "sk-ant-oat01-fake".into());
    let auth = service
        .prepare_managed_launch(&mut launch, None, &LaunchChat::None)
        .await
        .unwrap();
    assert_eq!(auth, ClaudeLaunchAuth::Fixed);

    // A fake API that records the credential it gets.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(parking_lot::Mutex::new(String::new()));
    let sink = Arc::clone(&seen);
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = vec![0u8; 16384];
            let read = socket.read(&mut buffer).await.unwrap_or(0);
            sink.lock()
                .push_str(&String::from_utf8_lossy(&buffer[..read]));
            let body =
                r#"{"type":"error","error":{"type":"authentication_error","message":"fake"}}"#;
            let reply = format!(
                "HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
        }
    });
    let profile = root.path().join("profile");
    std::fs::create_dir_all(&profile).unwrap();
    let settings = serde_json::json!({ "env": {
        "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{port}"),
        "ANTHROPIC_AUTH_TOKEN": "fake-settings-token",
    }});
    std::fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    let mut launch = config(&outcome.command, outcome.args);
    launch.env.insert(
        "CLAUDE_CONFIG_DIR".into(),
        profile.to_string_lossy().into_owned(),
    );
    launch
        .env
        .insert("CLAUDE_CODE_MAX_RETRIES".into(), "0".into());
    let manager = Arc::new(crate::acp::manager::AcpManager::with_claude_agent(
        vec![],
        Arc::new(service),
    ));
    let cwd = tempfile::tempdir().unwrap();
    let mut session = OneShotSession::start(
        &manager,
        OneShotRequest {
            config: launch,
            cwd: cwd.path().to_string_lossy().into_owned(),
            model: None,
            project_id: None,
            tools: Default::default(),
            mcp_servers: vec![],
            forbid_tools: false,
        },
    )
    .await
    .expect("the one-shot session starts");
    let _ = session
        .prompt("hi", std::time::Duration::from_secs(60))
        .await;
    session.dispose().await;
    assert!(
        seen.lock().contains("fake-settings-token"),
        "the credential of settings.json reached the API"
    );
    println!("one-shot sent the settings.json credential");
}
