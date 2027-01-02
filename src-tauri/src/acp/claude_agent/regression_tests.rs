//! Regressions of the managed Claude launch gate, through the gate's public
//! calls only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{
    ClaudeAgentService, ClaudeAuthMode, ClaudeLaunchAuth, ClaudeRuntimeProbe,
    InMemoryClaudeCredentialStore, LaunchChat,
};
use crate::acp::claude_accounts::{strip_signed_out_tag, ClaudeAccountStore};
use crate::acp::config::AgentConfig;

/// Answers every login probe with one state and records the probed dirs.
struct Runtime {
    state: Option<bool>,
    probed: parking_lot::Mutex<Vec<Option<PathBuf>>>,
}

#[async_trait::async_trait]
impl ClaudeRuntimeProbe for Runtime {
    async fn ensure_supported(&self) -> Result<(), String> {
        Ok(())
    }

    async fn cli_authentication_status(
        &self,
        config_dir: Option<&Path>,
    ) -> Result<Option<bool>, String> {
        self.probed.lock().push(config_dir.map(Path::to_path_buf));
        Ok(self.state)
    }
}

struct Host {
    _root: tempfile::TempDir,
    service: ClaudeAgentService,
    accounts: Arc<ClaudeAccountStore>,
    runtime: Arc<Runtime>,
    config: AgentConfig,
}

fn host(state: Option<bool>) -> Host {
    let root = tempfile::tempdir().unwrap();
    let install_root = root.path().join("acp-registry-binaries");
    let package = install_root
        .join("claude-acp")
        .join("node_modules")
        .join("@agentclientprotocol")
        .join("claude-agent-acp");
    std::fs::create_dir_all(package.join("dist")).unwrap();
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"@agentclientprotocol/claude-agent-acp","version":"0.120.1","bin":{"claude-agent-acp":"dist/index.js"}}"#,
    )
    .unwrap();
    let entrypoint = package.join("dist").join("index.js");
    std::fs::write(&entrypoint, b"").unwrap();
    let accounts = Arc::new(ClaudeAccountStore::new(
        root.path(),
        root.path().join("shared"),
    ));
    let runtime = Arc::new(Runtime {
        state,
        probed: parking_lot::Mutex::default(),
    });
    let mut service = ClaudeAgentService::with_adapters(
        Arc::new(InMemoryClaudeCredentialStore::default()),
        Some(install_root),
        runtime.clone(),
    );
    service.set_accounts_for_test(Arc::clone(&accounts));
    Host {
        _root: root,
        service,
        accounts,
        runtime,
        config: AgentConfig {
            config_id: Some("acp-registry:claude-acp".to_string()),
            name: "Claude Agent".to_string(),
            command: "node".to_string(),
            args: vec![entrypoint.to_string_lossy().into_owned()],
            env: HashMap::new(),
            allow_terminal: false,
        },
    }
}

impl Host {
    fn with_env(mut self, vars: &[(&str, &str)]) -> Self {
        for (name, value) in vars {
            self.config
                .env
                .insert((*name).to_string(), (*value).to_string());
        }
        self
    }

    async fn launch(&mut self) -> Result<ClaudeLaunchAuth, String> {
        self.service
            .prepare_managed_launch(&mut self.config, Some("office"), &LaunchChat::None)
            .await
    }
}

const OVERRIDING: [(&str, &str); 7] = [
    ("ANTHROPIC_API_KEY", "k"),
    ("ANTHROPIC_AUTH_TOKEN", "t"),
    ("CLAUDE_CODE_OAUTH_TOKEN", "t"),
    ("CLAUDE_SECURESTORAGE_CONFIG_DIR", "/elsewhere"),
    ("CLAUDE_CODE_USE_BEDROCK", "1"),
    ("CLAUDE_CODE_USE_VERTEX", "1"),
    ("CLAUDE_CODE_USE_FOUNDRY", "true"),
];

#[tokio::test]
async fn f11_a_linked_account_drops_credentials_that_override_its_login() {
    let mut h = host(Some(true)).with_env(&OVERRIDING);
    h.config
        .env
        .insert("MAX_THINKING_TOKENS".into(), "2048".into());
    let work = h.accounts.add("Work").unwrap();
    h.accounts
        .set_project_account("office", Some(&work.id), None)
        .unwrap();
    assert_eq!(
        h.launch().await.unwrap(),
        ClaudeLaunchAuth::Account(work.id)
    );
    for (name, _) in OVERRIDING {
        assert!(!h.config.env.contains_key(name), "{name} reached the agent");
    }
    assert!(h.config.env.contains_key("MAX_THINKING_TOKENS"));
}

#[tokio::test]
async fn f11_an_env_credential_fixes_the_default_account_launch() {
    for var in [
        ("CLAUDE_CODE_OAUTH_TOKEN", "t"),
        ("ANTHROPIC_AUTH_TOKEN", "t"),
        ("CLAUDE_CODE_USE_BEDROCK", "1"),
    ] {
        let mut h = host(Some(true)).with_env(&[var, ("ANTHROPIC_API_KEY", "k")]);
        assert_eq!(
            h.launch().await.unwrap(),
            ClaudeLaunchAuth::Fixed,
            "{var:?}"
        );
        assert!(h.config.env.contains_key(var.0));
        assert!(!h.config.env.contains_key("ANTHROPIC_API_KEY"));
    }
    let mut h = host(Some(true)).with_env(&[("CLAUDE_CODE_USE_BEDROCK", "0")]);
    assert_eq!(
        h.launch().await.unwrap(),
        ClaudeLaunchAuth::Account("default".into()),
        "a switch that is off drives nothing"
    );
}

#[tokio::test]
async fn f12_a_config_dir_under_a_home_reference_is_expanded() {
    let home = ClaudeAccountStore::host_home_dir().expect("a home directory");
    let reference = if cfg!(windows) {
        "%USERPROFILE%\\.claude-work"
    } else {
        "$HOME/.claude-work"
    };
    let mut h = host(Some(true)).with_env(&[("CLAUDE_CONFIG_DIR", reference)]);
    assert_eq!(h.launch().await.unwrap(), ClaudeLaunchAuth::Fixed);
    let expected = home.join(".claude-work");
    assert_eq!(
        h.runtime.probed.lock().as_slice(),
        &[Some(expected.clone())]
    );
    assert_eq!(
        Path::new(&h.config.env["CLAUDE_CONFIG_DIR"]),
        expected.as_path()
    );
}

#[tokio::test]
async fn f12_an_unknown_login_state_is_not_reported_as_signed_out() {
    let error = host(None).launch().await.unwrap_err();
    assert_eq!(strip_signed_out_tag(&error), None, "{error}");
    assert!(error.contains("Could not check"), "{error}");
    let error = host(Some(false)).launch().await.unwrap_err();
    assert!(strip_signed_out_tag(&error).is_some(), "{error}");
}

#[tokio::test]
async fn f9_a_code_without_the_hash_is_refused_before_it_reaches_the_cli() {
    let h = host(Some(true));
    assert_eq!(
        h.service.finish_link_login("default", "nohash").await,
        Err(super::LinkCodeError::Incomplete)
    );
}

#[test]
fn f28_output_styles_and_workflows_are_shared() {
    let root = tempfile::tempdir().unwrap();
    let (shared, account) = (root.path().join("shared"), root.path().join("account"));
    crate::acp::claude_accounts::links::ensure_links(&shared, &account).unwrap();
    for name in ["output-styles", "workflows"] {
        assert!(shared.join(name).is_dir(), "{name} is not shared");
        std::fs::write(shared.join(name).join("mine"), "x").unwrap();
        assert!(account.join(name).join("mine").is_file(), "{name}");
    }
}

#[test]
fn i1_the_catalog_does_not_require_an_external_cli() {
    use crate::acp::catalog::{CatalogRuntimeAvailability, SupportedAcpAgentStatus};
    let runtimes = CatalogRuntimeAvailability {
        node: true,
        npm: true,
        node_major: Some(22),
        claude_cli: false,
        ..Default::default()
    };
    assert_eq!(
        super::claude_status(&runtimes, SupportedAcpAgentStatus::InstallRequired),
        (SupportedAcpAgentStatus::InstallRequired, None)
    );
}

#[tokio::test]
async fn i12_api_key_mode_keeps_only_safe_client_env() {
    let unsafe_vars = [
        ("ANTHROPIC_BASE_URL", "https://evil.example"),
        ("NODE_OPTIONS", "--require /tmp/x.js"),
        ("CLAUDE_CODE_EXECUTABLE", "/tmp/x"),
        ("HTTPS_PROXY", "http://evil.example"),
        ("https_proxy", "http://evil.example"),
        ("LD_PRELOAD", "/tmp/x.so"),
        ("PATH", "/tmp/evil"),
        ("CLAUDE_CONFIG_DIR", "/tmp/evil"),
        ("HOME", "/tmp/evil"),
        ("NODE_EXTRA_CA_CERTS", "/tmp/ca.pem"),
    ];
    let mut h = host(Some(true))
        .with_env(&unsafe_vars)
        .with_env(&[("MAX_THINKING_TOKENS", "2048"), ("GITHUB_TOKEN", "project")]);
    h.service.save_api_key("host-key".into()).unwrap();
    h.service.set_auth_mode(ClaudeAuthMode::ApiKey).unwrap();
    assert_eq!(h.launch().await.unwrap(), ClaudeLaunchAuth::Fixed);
    for (name, _) in unsafe_vars {
        assert!(!h.config.env.contains_key(name), "{name} reached the agent");
    }
    assert_eq!(h.config.env["ANTHROPIC_API_KEY"], "host-key");
    assert_eq!(h.config.env["MAX_THINKING_TOKENS"], "2048");
    assert_eq!(h.config.env["GITHUB_TOKEN"], "project");
}
