use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::acp::claude_agent::LaunchChat;
use crate::acp::codex_accounts::CodexAccountStore;
use crate::acp::codex_agent::accounts::FixedLogins;
use crate::acp::codex_agent::CODEX_ACP_CONFIG_ID;

struct Fixture {
    root: tempfile::TempDir,
    service: CodexAgentService,
    account_id: String,
    account: PathBuf,
    shared: PathBuf,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state");
    let shared = root.path().join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("config.toml"), "[hooks.state.\"k\"]\n").unwrap();
    std::fs::write(shared.join("hooks.json"), "{}").unwrap();
    let store = Arc::new(CodexAccountStore::new(&state, shared.clone()));
    let account = store.add("Work").unwrap();
    store.set_default(&account.id).unwrap();
    let dir = store.config_dir(&account.id).unwrap();
    Fixture {
        service: CodexAgentService::with_probe(store, Arc::new(FixedLogins::new(&[]))),
        account_id: account.id,
        account: dir,
        shared,
        root,
    }
}

fn config(version: &str) -> AgentConfig {
    AgentConfig {
        config_id: Some(CODEX_ACP_CONFIG_ID.to_string()),
        name: "Codex".to_string(),
        command: "npx".to_string(),
        args: vec![
            "-y".to_string(),
            format!("@agentclientprotocol/codex-acp@{version}"),
        ],
        env: HashMap::new(),
        allow_terminal: false,
    }
}

async fn launch(f: &Fixture, config: &mut AgentConfig) -> CodexLaunchAuth {
    f.service
        .prepare_managed_launch(config, None, &LaunchChat::None)
        .await
        .unwrap()
}

#[cfg(unix)]
fn with_installs(f: &mut Fixture, config: &mut AgentConfig) {
    use std::os::unix::fs::PermissionsExt;
    let bin = f.root.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("node"), "").unwrap();
    std::fs::set_permissions(bin.join("node"), std::fs::Permissions::from_mode(0o755)).unwrap();
    config
        .env
        .insert("PATH".into(), bin.to_str().unwrap().into());
    f.service.installs = Some(install::tests::working_installs(
        &f.root.path().join("state"),
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn chat_and_sign_in_launches_use_the_managed_install() {
    let mut f = fixture();
    let mut chat = config("2.18.0");
    with_installs(&mut f, &mut chat);
    let mut sign_in = chat.clone();
    assert_eq!(
        launch(&f, &mut chat).await,
        CodexLaunchAuth::Account(f.account_id.clone())
    );
    f.service
        .prepare_sign_in_config(&mut sign_in, &f.account_id)
        .await
        .unwrap();
    for launched in [&chat, &sign_in] {
        assert_ne!(launched.command, "npx");
        assert!(launched.args[0].contains(".codex-acp-npm/2.18.0"));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn other_agents_keep_their_launch() {
    let mut f = fixture();
    let mut other = config("2.18.0");
    with_installs(&mut f, &mut other);
    other.config_id = Some("acp-registry:gemini".into());
    assert_eq!(launch(&f, &mut other).await, CodexLaunchAuth::Unmanaged);
    assert_eq!(other.command, "npx");
}

struct Hooks {
    shared_key: String,
    account_key: String,
    calls: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl LaunchProbe for Hooks {
    async fn requires_openai_auth(
        &self,
        _: &Path,
        _: Option<&str>,
        _: Option<&str>,
        _: &[String],
    ) -> Option<bool> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Some(true)
    }

    async fn hook_state(
        &self,
        _: &Path,
        _: Option<&str>,
        _: Option<&str>,
    ) -> Option<(Value, Value)> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Some((
            json!({ "config": { "hooks": { "state": {
                self.shared_key.clone(): { "trusted_hash": "sha256:ab" }
            } } } }),
            json!({ "data": [{ "hooks": [
                { "key": self.account_key, "source": "user", "command": "true" }
            ] }] }),
        ))
    }
}

fn with_hooks(f: &mut Fixture) -> Arc<Hooks> {
    let key = |dir: &Path| format!("{}/hooks.json:stop:0:0", dir.display());
    let probe = Arc::new(Hooks {
        shared_key: key(&f.shared),
        account_key: key(&f.account),
        calls: Default::default(),
    });
    f.service.launch_probe = Some(probe.clone());
    probe
}

fn calls(probe: &Hooks) -> usize {
    probe.calls.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(unix)]
#[tokio::test]
async fn hook_trust_reaches_the_launch_config() {
    let mut f = fixture();
    let probe = with_hooks(&mut f);
    let mut chat = config("2.18.0");
    chat.env
        .insert(CODEX_CONFIG_ENV.into(), r#"{"model":"m"}"#.into());
    let before = std::fs::read(f.shared.join("config.toml")).unwrap();
    launch(&f, &mut chat).await;
    let sent: Value = serde_json::from_str(&chat.env[CODEX_CONFIG_ENV]).unwrap();
    assert_eq!(sent["model"], "m");
    assert_eq!(
        sent["hooks"]["state"][&probe.account_key],
        json!({ "trusted_hash": "sha256:ab" })
    );
    assert_eq!(std::fs::read(f.shared.join("config.toml")).unwrap(), before);
}

#[cfg(unix)]
#[tokio::test]
async fn hook_trust_is_skipped_when_it_does_not_apply() {
    let mut f = fixture();
    let probe = with_hooks(&mut f);
    let mut old = config("1.12.0");
    launch(&f, &mut old).await;
    assert!(!old.env.contains_key(CODEX_CONFIG_ENV));
    let mut broken = config("2.18.0");
    broken.env.insert(CODEX_CONFIG_ENV.into(), "{".into());
    launch(&f, &mut broken).await;
    assert_eq!(broken.env[CODEX_CONFIG_ENV], "{");
    std::fs::write(f.shared.join("config.toml"), "model = 'm'\n").unwrap();
    let mut plain = config("2.18.0");
    launch(&f, &mut plain).await;
    assert!(!plain.env.contains_key(CODEX_CONFIG_ENV));
    assert_eq!(calls(&probe), 0);
}

#[tokio::test]
async fn a_plain_signed_in_fixed_home_needs_no_account_read() {
    let mut f = fixture();
    let probe = with_hooks(&mut f);
    assert!(f.account.is_dir());
    let home = f.root.path().join("fixed");
    std::fs::create_dir_all(&home).unwrap();
    let env = LaunchEnv::with_host(&HashMap::new(), HashMap::new());
    let mut chat = config("2.18.0");
    chat.env
        .insert("CODEX_HOME".into(), home.to_str().unwrap().into());
    assert_eq!(launch(&f, &mut chat).await, CodexLaunchAuth::Fixed);
    assert!(f.service.has_account(&f.account_id).unwrap());
    assert!(!f.service.self_authenticated(&home, &env, true).await);
    assert_eq!(calls(&probe), 0);
    assert!(!f.service.self_authenticated(&home, &env, false).await);
    assert_eq!(calls(&probe), 1);
}

#[test]
fn escaped_references_survive_expansion() {
    let value = json!({ "a": "$HOME/%HOME%" });
    let escaped = escape_references(&value.to_string());
    let base = HashMap::from([("HOME".to_string(), "/h".to_string())]);
    let expanded = crate::pty::env_expand::expand_env_references(&escaped, &base, false);
    assert_eq!(serde_json::from_str::<Value>(&expanded).unwrap(), value);
}

/// The separate `troupe-server codex` process finds the install from its
/// state dir. Runs in a child process so the host-wide registration and the
/// PATH do not leak into other tests.
#[cfg(unix)]
#[test]
fn a_separate_process_finds_the_bundled_codex_from_the_state_dir() {
    const CHILD: &str = "TROUPE_TEST_CODEX_STATE";
    if let Ok(state) = std::env::var(CHILD) {
        let state = PathBuf::from(state);
        let service = CodexAgentService::system(state.join("acp-registry-binaries"));
        let id = service.insert_profile("Work").unwrap().id;
        service.run_account_cli_login(&id).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let snapshot = runtime.block_on(service.profile_list()).unwrap();
        assert!(snapshot
            .profiles
            .iter()
            .all(|row| row.signed_in == Some(true)));
        runtime.block_on(service.remove_account(&id)).unwrap();
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state");
    let home = root.path().join("home");
    let empty = root.path().join("empty");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&empty).unwrap();
    let codex = install::tests::seed_install(&state, "2.18.0");
    let log = root.path().join("calls");
    std::fs::write(
        &codex,
        format!("#!/bin/sh\necho \"$@\" >> '{}'\n", log.display()),
    )
    .unwrap();
    let name = concat!(
        module_path!(),
        "::a_separate_process_finds_the_bundled_codex_from_the_state_dir"
    );
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
        .env(CHILD, &state)
        .env("HOME", &home)
        .env("PATH", &empty)
        .env("SHELL", "/usr/bin/env")
        .env_remove("CODEX_PATH")
        .env_remove("CODEX_HOME")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let calls = std::fs::read_to_string(log).unwrap();
    for call in ["login --device-auth", "login status", "logout"] {
        assert!(calls.lines().any(|line| line == call), "{call}: {calls}");
    }
}

/// Real Codex checks for fixed homes and hook trust. Run by hand with
/// `TROUPE_REAL_CODEX=<codex binary>` and `--ignored --nocapture`.
#[cfg(unix)]
#[tokio::test]
#[ignore = "needs a real codex binary"]
async fn manual_real_codex_launch_checks() {
    let codex = std::env::var("TROUPE_REAL_CODEX").unwrap();
    let mut f = fixture();
    f.service.login_probe = Arc::new(crate::acp::codex_agent::SystemCodexLoginProbe);
    f.service.launch_probe = Some(Arc::new(SystemLaunchProbe));
    let fixed = f.root.path().join("fixed");
    std::fs::create_dir_all(&fixed).unwrap();
    let fixed_config = |extra: &[(&str, &str)]| {
        let mut c = config("2.18.0");
        c.env.insert("CODEX_PATH".into(), codex.clone());
        c.env
            .insert("CODEX_HOME".into(), fixed.to_str().unwrap().into());
        c.env.insert("OPENAI_API_KEY".into(), "sk-test".into());
        for (k, v) in extra {
            c.env.insert((*k).into(), (*v).into());
        }
        c
    };
    let run = |mut c: AgentConfig| {
        let service = &f.service;
        async move {
            let result = service
                .prepare_managed_launch(&mut c, None, &LaunchChat::None)
                .await;
            (result, c.env.contains_key("OPENAI_API_KEY"))
        }
    };
    let plain = run(fixed_config(&[])).await;
    println!("plain signed-out home: {:?}", plain.0);
    assert!(plain.0.is_err());
    let overrides = r#"{"model_provider":"gw","model_providers":{"gw":{"name":"GW","base_url":"http://127.0.0.1:9/v1","env_key":"OPENAI_API_KEY","http_headers":{"X-A":"b"}}}}"#;
    let overridden = run(fixed_config(&[(CODEX_CONFIG_ENV, overrides)])).await;
    println!("CODEX_CONFIG provider: {overridden:?}");
    assert_eq!(overridden, (Ok(CodexLaunchAuth::Fixed), true));
    let ollama = run(fixed_config(&[("MODEL_PROVIDER", "ollama")])).await;
    println!("MODEL_PROVIDER=ollama: {ollama:?}");
    assert_eq!(ollama, (Ok(CodexLaunchAuth::Fixed), true));
    std::fs::write(fixed.join("config.toml"), "model_provider = \"ollama\"\n").unwrap();
    let toml = run(fixed_config(&[])).await;
    println!("config.toml provider: {toml:?}");
    assert_eq!(toml, (Ok(CodexLaunchAuth::Fixed), true));

    std::fs::write(f.shared.join("config.toml"), "").unwrap();
    std::fs::write(
        f.shared.join("hooks.json"),
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo hi"}]}]}}"#,
    )
    .unwrap();
    let target = |home| ProbeTarget {
        home,
        codex_bin: Some(&codex),
        project_path: None,
    };
    let list = json!({ "cwds": ["/tmp"] });
    let listed = app_server::request(&target(&f.shared), &[], "hooks/list", list.clone())
        .await
        .unwrap();
    let hook = &listed["data"][0]["hooks"][0];
    let edit = json!({ "edits": [{
        "keyPath": format!("hooks.state.{}.trusted_hash", hook["key"]),
        "value": hook["currentHash"],
        "mergeStrategy": "replace"
    }] });
    app_server::request(&target(&f.shared), &[], "config/batchWrite", edit)
        .await
        .unwrap();
    let before = app_server::request(&target(&f.account), &[], "hooks/list", list.clone())
        .await
        .unwrap();
    println!(
        "account hook before: {}",
        before["data"][0]["hooks"][0]["trustStatus"]
    );

    let mut chat = config("2.18.0");
    chat.env.insert("CODEX_PATH".into(), codex.clone());
    let env = LaunchEnv::read(&chat.env);
    f.service
        .carry_hook_trust(&mut chat, &f.account, &env)
        .await;
    let sent: Value = serde_json::from_str(&chat.env[CODEX_CONFIG_ENV]).unwrap();
    let state = sent["hooks"]["state"].as_object().unwrap();
    let entries: Vec<String> = state
        .iter()
        .map(|(k, v)| format!("{} = {{ trusted_hash = {} }}", json!(k), v["trusted_hash"]))
        .collect();
    let args = [
        "-c".to_string(),
        format!("hooks={{ state = {{ {} }} }}", entries.join(", ")),
    ];
    let after = app_server::request(&target(&f.account), &args, "hooks/list", list)
        .await
        .unwrap();
    let status = &after["data"][0]["hooks"][0]["trustStatus"];
    println!("account hook after: {status}");
    assert_eq!(status, "trusted");
}
