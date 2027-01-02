//! Launch preparation through the public entry point: credential stripping,
//! provider overrides, expanded env references and self-authenticated fixed
//! homes.

use std::collections::HashMap;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::Arc;

use super::{CodexAgentService, CodexLaunchAuth, CodexLoginStatus, CODEX_ACP_CONFIG_ID};
#[cfg(unix)]
use super::{CODEX_HOME_ENV, STRIP_CODEX_API_CREDENTIALS};
use crate::acp::claude_agent::LaunchChat;
#[cfg(unix)]
use crate::acp::codex_accounts::strip_signed_out_tag;
use crate::acp::codex_accounts::CodexAccountStore;
use crate::acp::config::AgentConfig;

const CREDENTIALS: [&str; 9] = [
    "OPENAI_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "CODEX_API_KEY",
    "DEFAULT_AUTH_REQUEST",
    "OPENAI_FEDERATION_RULE_ID",
    "OPENAI_IDENTITY_TOKEN_FILE",
    "OPENAI_IDENTITY_TOKEN_SOURCE",
    "OPENAI_SPIFFE_AUDIENCE",
    "OPENAI_SPIFFE_ID",
];

/// Reports a fixed login state and records the binary and PATH it was given.
#[derive(Default)]
struct Probe {
    signed_out: bool,
    seen: parking_lot::Mutex<Vec<(Option<String>, Option<String>)>>,
}

#[async_trait::async_trait]
impl CodexLoginStatus for Probe {
    async fn login_status(
        &self,
        _codex_home: Option<&Path>,
        codex_bin: Option<&str>,
        project_path: Option<&str>,
    ) -> Result<Option<bool>, String> {
        self.seen.lock().push((
            codex_bin.map(str::to_string),
            project_path.map(str::to_string),
        ));
        Ok(Some(!self.signed_out))
    }
}

struct Host {
    // Kept alive for the service; only Unix tests read it.
    #[cfg_attr(not(unix), allow(dead_code))]
    root: tempfile::TempDir,
    service: CodexAgentService,
    account_id: String,
}

fn host_with(probe: Arc<dyn CodexLoginStatus>, linked: bool) -> Host {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(CodexAccountStore::new(
        &root.path().join("state"),
        root.path().join("shared"),
    ));
    let account = store.add("Work").unwrap();
    if linked {
        store
            .set_project_account("office", Some(&account.id), None)
            .unwrap();
    }
    Host {
        root,
        service: CodexAgentService::with_probe(store, probe),
        account_id: account.id,
    }
}

fn host(linked: bool) -> Host {
    host_with(Arc::new(Probe::default()), linked)
}

fn config(env: &[(&str, &str)]) -> AgentConfig {
    AgentConfig {
        config_id: Some(CODEX_ACP_CONFIG_ID.to_string()),
        name: "Codex".to_string(),
        command: "codex-acp".to_string(),
        args: Vec::new(),
        env: env
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect::<HashMap<_, _>>(),
        allow_terminal: false,
    }
}

async fn launch(host: &Host, config: &mut AgentConfig) -> Result<CodexLaunchAuth, String> {
    host.service
        .prepare_managed_launch(config, Some("office"), &LaunchChat::None)
        .await
}

#[cfg(unix)]
fn fixed_home(host: &Host) -> String {
    let dir = host.root.path().join("fixed");
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_str().unwrap().to_string()
}

#[tokio::test]
async fn a_linked_account_drops_every_codex_credential() {
    let h = host(true);
    let env: Vec<(&str, &str)> = CREDENTIALS.iter().map(|name| (*name, "secret")).collect();
    let mut config = config(&env);
    let auth = launch(&h, &mut config).await.unwrap();
    assert_eq!(auth, CodexLaunchAuth::Account(h.account_id.clone()));
    for name in CREDENTIALS {
        assert!(!config.env.contains_key(name), "{name} was kept");
    }
}

#[tokio::test]
async fn a_provider_override_makes_the_launch_fixed() {
    for linked in [false, true] {
        let h = host(linked);
        for entry in [
            ("MODEL_PROVIDER", "ollama"),
            ("CODEX_CONFIG", r#"{"model_provider":"gateway"}"#),
        ] {
            let mut config = config(&[entry]);
            assert_eq!(
                launch(&h, &mut config).await.unwrap(),
                CodexLaunchAuth::Fixed,
                "{entry:?}"
            );
        }
    }
}

#[tokio::test]
async fn config_without_another_provider_keeps_the_account() {
    let h = host(true);
    for entry in [
        ("CODEX_CONFIG", r#"{"tool_timeout_sec":60}"#),
        ("CODEX_CONFIG", r#"{"model_provider":"openai"}"#),
        ("CODEX_CONFIG", "not json"),
        ("MODEL_PROVIDER", "openai"),
        ("MODEL_PROVIDER", ""),
    ] {
        let mut config = config(&[entry]);
        assert_eq!(
            launch(&h, &mut config).await.unwrap(),
            CodexLaunchAuth::Account(h.account_id.clone()),
            "{entry:?}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn env_references_are_expanded_before_the_probe() {
    let base = std::env::var("HOME").expect("HOME is set");
    for form in ["$HOME", "${HOME}", "%HOME%"] {
        let probe = Arc::new(Probe::default());
        let h = host_with(probe.clone(), true);
        let mut config = config(&[
            ("CODEX_PATH", &format!("{form}/bin/codex")),
            ("PATH", &format!("{form}/bin")),
        ]);
        launch(&h, &mut config).await.unwrap();
        assert_eq!(
            probe.seen.lock().as_slice(),
            &[(
                Some(format!("{base}/bin/codex")),
                Some(format!("{base}/bin"))
            )],
            "{form}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn an_env_reference_in_codex_home_is_expanded() {
    let base = std::env::var("HOME").expect("HOME is set");
    let h = host(false);
    // Climb from HOME to the temp dir, so the test creates nothing in HOME.
    let climb = "../".repeat(Path::new(&base).components().count());
    let target = fixed_home(&h);
    let relative = target.trim_start_matches('/');
    let mut config = config(&[(CODEX_HOME_ENV, &format!("${{HOME}}/{climb}{relative}"))]);
    assert_eq!(
        launch(&h, &mut config).await.unwrap(),
        CodexLaunchAuth::Fixed
    );
    let used = PathBuf::from(&config.env[CODEX_HOME_ENV]);
    assert_eq!(used, PathBuf::from(format!("{base}/{climb}{relative}")));
}

/// A fake Codex CLI. `login status` exits with `status`. `app-server` answers
/// `account/read` with `requiresOpenaiAuth` false when `config.toml` or a
/// `-c model_provider=` override names the `custom` provider.
#[cfg(unix)]
fn fake_codex(host: &Host, status: i32) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = host.root.path().join("fake-codex");
    let script = r#"#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
if args[:2] == ["login", "status"]:
    sys.exit(STATUS)
cfg = os.path.join(os.environ["CODEX_HOME"], "config.toml")
custom = os.path.exists(cfg) and 'model_provider = "custom"' in open(cfg).read()
custom = custom or 'model_provider="custom"' in args
with open(os.path.join(os.environ["CODEX_HOME"], "probe-args"), "w") as f:
    f.write("\n".join(args))
for raw in sys.stdin:
    msg = json.loads(raw)
    if "id" not in msg:
        continue
    result = {}
    if msg["method"] == "account/read":
        result = {"account": None, "requiresOpenaiAuth": not custom}
    print(json.dumps({"id": msg["id"], "result": result}), flush=True)
"#
    .replace("STATUS", &status.to_string());
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_str().unwrap().to_string()
}

#[cfg(unix)]
fn system_host() -> Host {
    let mut h = host_with(Arc::new(super::SystemCodexLoginProbe), false);
    h.service = h.service.with_system_setup(None);
    h
}

#[cfg(unix)]
#[tokio::test]
async fn a_fixed_home_with_a_custom_provider_starts_signed_out_and_keeps_its_keys() {
    for status in [1, 0] {
        let h = system_host();
        let bin = fake_codex(&h, status);
        let home = fixed_home(&h);
        std::fs::write(
            Path::new(&home).join("config.toml"),
            "model_provider = \"custom\"\n",
        )
        .unwrap();
        let mut config = config(&[
            (CODEX_HOME_ENV, &home),
            ("CODEX_PATH", &bin),
            ("OPENAI_API_KEY", "project-key"),
        ]);
        assert_eq!(
            launch(&h, &mut config).await.unwrap(),
            CodexLaunchAuth::Fixed
        );
        assert_eq!(config.env["OPENAI_API_KEY"], "project-key");
        assert!(!config.env.contains_key(STRIP_CODEX_API_CREDENTIALS));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_provider_from_codex_config_reaches_the_account_read() {
    let h = system_host();
    let bin = fake_codex(&h, 1);
    let home = fixed_home(&h);
    let overrides = r#"{"model_provider":"custom","model_providers":{"custom":{"name":"Custom","base_url":"http://127.0.0.1:9/v1","env_key":"OPENAI_API_KEY","http_headers":{"X-Key":"header-secret"}}}}"#;
    let mut config = config(&[
        (CODEX_HOME_ENV, &home),
        ("CODEX_PATH", &bin),
        ("CODEX_CONFIG", overrides),
        ("OPENAI_API_KEY", "project-key"),
    ]);
    assert_eq!(
        launch(&h, &mut config).await.unwrap(),
        CodexLaunchAuth::Fixed
    );
    assert_eq!(config.env["OPENAI_API_KEY"], "project-key");
    let args = std::fs::read_to_string(Path::new(&home).join("probe-args")).unwrap();
    assert!(args.contains("model_providers.custom="), "{args}");
    assert!(!args.contains("header-secret"), "{args}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_default_auth_request_starts_a_fixed_home_and_keeps_its_keys() {
    for status in [1, 0] {
        let h = system_host();
        let bin = fake_codex(&h, status);
        let home = fixed_home(&h);
        let request = r#"{"methodId":"api-key"}"#;
        let mut config = config(&[
            (CODEX_HOME_ENV, &home),
            ("CODEX_PATH", &bin),
            ("DEFAULT_AUTH_REQUEST", request),
            ("CODEX_API_KEY", "project-key"),
        ]);
        assert_eq!(
            launch(&h, &mut config).await.unwrap(),
            CodexLaunchAuth::Fixed
        );
        assert_eq!(config.env["DEFAULT_AUTH_REQUEST"], request);
        assert_eq!(config.env["CODEX_API_KEY"], "project-key");
        assert!(!config.env.contains_key(STRIP_CODEX_API_CREDENTIALS));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_plain_signed_out_fixed_home_is_still_rejected() {
    let h = system_host();
    let bin = fake_codex(&h, 1);
    let home = fixed_home(&h);
    for request in ["", "not json", r#"{"methodId":"unknown"}"#] {
        let mut config = config(&[
            (CODEX_HOME_ENV, &home),
            ("CODEX_PATH", &bin),
            ("DEFAULT_AUTH_REQUEST", request),
            ("OPENAI_API_KEY", "project-key"),
        ]);
        let error = launch(&h, &mut config).await.unwrap_err();
        assert!(strip_signed_out_tag(&error).is_some(), "{error}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_linked_account_still_needs_a_login_with_a_default_auth_request() {
    let h = host_with(Arc::new(super::SystemCodexLoginProbe), true);
    let bin = fake_codex(&h, 1);
    let mut config = config(&[
        ("CODEX_PATH", &bin),
        ("DEFAULT_AUTH_REQUEST", r#"{"methodId":"api-key"}"#),
    ]);
    let error = launch(&h, &mut config).await.unwrap_err();
    assert!(strip_signed_out_tag(&error).is_some(), "{error}");
}
