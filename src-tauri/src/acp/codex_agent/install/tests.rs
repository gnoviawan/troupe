use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use super::*;

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// Lay out what `npm install` produces.
pub(crate) fn fake_install(prefix: &Path, version: &str) {
    let dir = layout::package_dir(prefix);
    let manifest = json!({
        "name": layout::PACKAGE,
        "version": version,
        "bin": { "codex-acp": "dist/index.js" },
        "dependencies": { "@openai/codex": "^0.180.0" }
    });
    write(&dir.join("package.json"), &manifest.to_string());
    write(&dir.join("dist/index.js"), "// adapter");
    write(
        &prefix.join("node_modules/@openai/codex/package.json"),
        "{}",
    );
    write(
        &layout::bundled_codex_path_for_test(prefix),
        "#!/bin/sh\nexit 0\n",
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Ok,
    Fail,
    Hang,
    WrongVersion,
    NoCodex,
}

struct FakeNpm {
    mode: Mutex<Mode>,
    calls: AtomicUsize,
    running: AtomicUsize,
    overlapped: AtomicUsize,
}

impl FakeNpm {
    fn new(mode: Mode) -> Arc<Self> {
        Arc::new(Self {
            mode: Mutex::new(mode),
            calls: AtomicUsize::new(0),
            running: AtomicUsize::new(0),
            overlapped: AtomicUsize::new(0),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl PackageInstaller for FakeNpm {
    async fn install(&self, prefix: &Path, spec: &str, _path: &str) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.running.fetch_add(1, Ordering::SeqCst) > 0 {
            self.overlapped.fetch_add(1, Ordering::SeqCst);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        let version = layout::pinned_version(spec).unwrap();
        let mode = *self.mode.lock();
        let result = match mode {
            Mode::Ok => {
                fake_install(prefix, version);
                Ok(())
            }
            Mode::Fail => {
                write(&prefix.join("partial"), "x");
                Err("npm exited with 1".to_string())
            }
            Mode::Hang => {
                write(&prefix.join("partial"), "x");
                std::future::pending().await
            }
            Mode::WrongVersion => {
                fake_install(prefix, "0.0.1");
                Ok(())
            }
            Mode::NoCodex => {
                fake_install(prefix, version);
                fs::remove_file(layout::bundled_codex_path_for_test(prefix)).unwrap();
                Ok(())
            }
        };
        self.running.fetch_sub(1, Ordering::SeqCst);
        result
    }
}

struct Cache {
    dir: tempfile::TempDir,
    npm: Arc<FakeNpm>,
    installs: CodexInstalls,
    /// A PATH holding a fake `node`.
    path: String,
}

fn cache(mode: Mode) -> Cache {
    let dir = tempfile::tempdir().unwrap();
    let npm = FakeNpm::new(mode);
    let installs = CodexInstalls::new(
        &dir.path().join("state"),
        npm.clone(),
        Duration::from_secs(20),
        Duration::from_secs(600),
    );
    let bin = dir.path().join("bin");
    write(
        &bin.join(if cfg!(windows) { "node.exe" } else { "node" }),
        "",
    );
    Cache {
        path: bin.to_str().unwrap().to_string(),
        dir,
        npm,
        installs,
    }
}

impl Cache {
    fn root(&self) -> PathBuf {
        self.installs.inner.root.clone()
    }

    async fn launch(&self, version: &str) -> AgentConfig {
        let mut config = npx(&["-y", &format!("{}@{version}", layout::PACKAGE)]);
        self.installs
            .prepare_launch(&mut config, Some(&self.path))
            .await;
        config
    }

    fn seed(&self, version: &str, idle_days: u64) {
        let prefix = self.root().join(version);
        fake_install(&prefix, version);
        let marker = prefix.join(".last-used");
        fs::write(&marker, "").unwrap();
        fs::File::options()
            .write(true)
            .open(marker)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(idle_days * 86_400))
            .unwrap();
    }

    async fn staging_gone(&self) -> bool {
        for _ in 0..100 {
            let left = fs::read_dir(self.root()).unwrap().flatten().any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(layout::STAGING_PREFIX)
            });
            if !left {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    }
}

fn npx(args: &[&str]) -> AgentConfig {
    AgentConfig {
        config_id: Some(crate::acp::codex_agent::CODEX_ACP_CONFIG_ID.to_string()),
        name: "Codex".to_string(),
        command: "npx".to_string(),
        args: args.iter().map(|arg| (*arg).to_string()).collect(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

/// Installs over a fake npm that always succeeds, for tests of callers.
#[cfg(unix)]
pub(crate) fn working_installs(state_dir: &Path) -> CodexInstalls {
    CodexInstalls::new(
        state_dir,
        FakeNpm::new(Mode::Ok),
        Duration::from_secs(20),
        Duration::from_secs(600),
    )
}

#[cfg(unix)]
pub(crate) fn seed_install(state_dir: &Path, version: &str) -> PathBuf {
    let prefix = layout::root_in(state_dir).join(version);
    fake_install(&prefix, version);
    layout::bundled_codex_path_for_test(&prefix)
}

#[test]
fn only_exact_pins_are_managed() {
    assert_eq!(
        layout::pinned_version("@agentclientprotocol/codex-acp@2.18.0"),
        Some("2.18.0")
    );
    for spec in [
        "@agentclientprotocol/codex-acp",
        "@agentclientprotocol/codex-acp@latest",
        "@agentclientprotocol/codex-acp@^2.18.0",
        "@agentclientprotocol/codex-acp@2.18",
        "@agentclientprotocol/codex-acp@2.18.0-beta.1",
        "@agentclientprotocol/codex-acp@2.18.0/../x",
        "@agentclientprotocol/codex-acp@02.18.0",
        "@agentclientprotocol/codex-acp-evil@2.18.0",
        "@zed-industries/codex-acp@0.9.0",
    ] {
        assert_eq!(layout::pinned_version(spec), None, "{spec}");
    }
}

#[test]
fn launch_shapes() {
    let spec = "@agentclientprotocol/codex-acp@2.18.0";
    for args in [&[spec][..], &["-y", spec], &["--yes", spec]] {
        assert_eq!(parse_launch(&npx(args)).unwrap().version, "2.18.0");
    }
    let config = npx(&["-y", spec, "--", "--flag"]);
    assert_eq!(parse_launch(&config).unwrap().rest, ["--flag"]);
    let mut windows = npx(&["-y", spec]);
    windows.command = r"C:\nodejs\npx.cmd".to_string();
    assert!(parse_launch(&windows).is_some());
    for args in [
        &[][..],
        &["-y"],
        &["--registry=http://x", spec],
        &["-p", spec, "codex-acp"],
    ] {
        assert!(parse_launch(&npx(args)).is_none(), "{args:?}");
    }
    let mut other = npx(&["-y", spec]);
    other.command = "bunx".to_string();
    assert!(parse_launch(&other).is_none());
}

#[test]
fn the_bundled_catalog_pins_a_managed_version() {
    assert!(catalog_version().is_some());
}

#[tokio::test]
async fn a_pinned_launch_installs_once_and_runs_the_entry_point() {
    let c = cache(Mode::Ok);
    let first = c.launch("2.18.0").await;
    let entry = layout::package_dir(&c.root().join("2.18.0")).join("dist/index.js");
    assert!(first.command.contains("node"), "{}", first.command);
    assert_eq!(first.args, [entry.to_str().unwrap()]);
    assert_eq!(launch_version(&first), Some((2, 18, 0)));
    let second = c.launch("2.18.0").await;
    assert_eq!(second.args, first.args);
    assert_eq!(c.npm.calls(), 1);
    assert!(c.staging_gone().await);
}

#[tokio::test]
async fn extra_arguments_are_kept() {
    let c = cache(Mode::Ok);
    let mut config = npx(&["-y", "@agentclientprotocol/codex-acp@2.18.0", "--extra"]);
    c.installs.prepare_launch(&mut config, Some(&c.path)).await;
    assert_eq!(config.args[1], "--extra");
}

#[tokio::test]
async fn concurrent_launches_share_one_install() {
    let c = cache(Mode::Ok);
    let launches = futures::future::join_all((0..5).map(|_| c.launch("2.18.0"))).await;
    assert_eq!(c.npm.calls(), 1);
    assert!(launches
        .iter()
        .all(|config| config.args == launches[0].args));
    assert_ne!(launches[0].command, "npx");
}

#[tokio::test]
async fn different_versions_install_one_at_a_time() {
    let c = cache(Mode::Ok);
    let (a, b) = tokio::join!(c.launch("2.17.0"), c.launch("2.18.0"));
    assert_ne!(a.args, b.args);
    assert_eq!(c.npm.calls(), 2);
    assert_eq!(c.npm.overlapped.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn two_hosts_on_one_state_dir_install_once() {
    let c = cache(Mode::Ok);
    let other = CodexInstalls::new(
        &c.dir.path().join("state"),
        c.npm.clone(),
        Duration::from_secs(20),
        Duration::ZERO,
    );
    let (a, b) = tokio::join!(
        c.installs.ensure("2.18.0", &c.path),
        other.ensure("2.18.0", &c.path)
    );
    assert!(a.is_some());
    assert_eq!(a, b);
    assert_eq!(c.npm.calls(), 1);
}

#[tokio::test]
async fn an_abandoned_wait_does_not_stop_the_install() {
    let c = cache(Mode::Ok);
    let waited = tokio::time::timeout(Duration::from_millis(5), c.launch("2.18.0")).await;
    assert!(waited.is_err());
    assert_ne!(c.launch("2.18.0").await.command, "npx");
    assert_eq!(c.npm.calls(), 1);
}

#[tokio::test]
async fn a_failed_install_keeps_the_npx_launch() {
    for mode in [Mode::Fail, Mode::WrongVersion, Mode::NoCodex] {
        let c = cache(mode);
        let config = c.launch("2.18.0").await;
        assert_eq!(config.command, "npx");
        assert_eq!(config.args, ["-y", "@agentclientprotocol/codex-acp@2.18.0"]);
        assert!(!c.root().join("2.18.0").exists());
        assert!(c.staging_gone().await);
        // A retry right away does not run npm again.
        assert_eq!(c.launch("2.18.0").await.command, "npx");
        assert_eq!(c.npm.calls(), 1);
    }
}

#[tokio::test]
async fn a_failed_install_is_retried_later() {
    let c = cache(Mode::Fail);
    let installs = CodexInstalls::new(
        &c.dir.path().join("state"),
        c.npm.clone(),
        Duration::from_secs(20),
        Duration::ZERO,
    );
    assert!(installs.ensure("2.18.0", &c.path).await.is_none());
    *c.npm.mode.lock() = Mode::Ok;
    assert!(installs.ensure("2.18.0", &c.path).await.is_some());
}

#[tokio::test]
async fn an_install_past_its_budget_falls_back() {
    let c = cache(Mode::Hang);
    let installs = CodexInstalls::new(
        &c.dir.path().join("state"),
        c.npm.clone(),
        Duration::from_millis(200),
        Duration::ZERO,
    );
    let mut config = npx(&["-y", "@agentclientprotocol/codex-acp@2.18.0"]);
    installs.prepare_launch(&mut config, Some(&c.path)).await;
    assert_eq!(config.command, "npx");
    assert!(c.staging_gone().await);
}

#[test]
fn the_install_budget_is_well_above_the_initialize_budget() {
    assert!(INSTALL_BUDGET >= Duration::from_secs(600));
}

#[tokio::test]
async fn other_launches_are_untouched() {
    let c = cache(Mode::Ok);
    let mut unpinned = npx(&["-y", "@agentclientprotocol/codex-acp@latest"]);
    c.installs
        .prepare_launch(&mut unpinned, Some(&c.path))
        .await;
    assert_eq!(unpinned.command, "npx");
    let mut custom = npx(&["-y", "@agentclientprotocol/codex-acp@2.18.0"]);
    custom
        .env
        .insert("NPM_CONFIG_REGISTRY".into(), "https://example.test".into());
    c.installs.prepare_launch(&mut custom, Some(&c.path)).await;
    assert_eq!(custom.command, "npx");
    assert_eq!(c.npm.calls(), 0);
}

#[tokio::test]
async fn a_damaged_install_is_replaced_and_stale_staging_removed() {
    let c = cache(Mode::Ok);
    c.seed("2.18.0", 0);
    fs::remove_file(layout::bundled_codex_path_for_test(
        &c.root().join("2.18.0"),
    ))
    .unwrap();
    write(&c.root().join(".staging-left/stage/x"), "x");
    assert_ne!(c.launch("2.18.0").await.command, "npx");
    assert_eq!(c.npm.calls(), 1);
    assert!(c.staging_gone().await);
}

#[tokio::test]
async fn old_versions_are_removed_after_an_install() {
    let c = cache(Mode::Ok);
    c.seed("2.14.0", 30);
    c.seed("2.15.0", 20);
    c.seed("2.16.0", 10);
    fs::create_dir_all(c.root().join("unrelated")).unwrap();
    c.launch("2.18.0").await;
    let left: Vec<String> = layout::installed(&c.root())
        .into_iter()
        .map(|v| v.0)
        .collect();
    assert_eq!(left, ["2.18.0", "2.16.0"]);
    assert!(c.root().join("unrelated").is_dir());
    assert!(c.staging_gone().await);
}

#[tokio::test]
async fn recently_used_and_running_versions_stay() {
    let c = cache(Mode::Ok);
    c.seed("2.14.0", 30);
    c.launch("2.14.0").await;
    c.seed("2.14.0", 30);
    c.seed("2.15.0", 0);
    c.seed("2.16.0", 0);
    c.launch("2.18.0").await;
    assert_eq!(layout::installed(&c.root()).len(), 4);
}

#[tokio::test]
async fn the_first_launch_of_a_process_prunes_old_versions() {
    let c = cache(Mode::Ok);
    c.seed("2.14.0", 30);
    c.seed("2.16.0", 10);
    c.seed("2.18.0", 5);
    c.launch("2.18.0").await;
    let left: Vec<String> = layout::installed(&c.root())
        .into_iter()
        .map(|v| v.0)
        .collect();
    assert_eq!(left, ["2.18.0", "2.16.0"]);
}

#[test]
fn an_entry_point_outside_the_package_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fake_install(dir.path(), "2.18.0");
    write(&dir.path().join("outside.js"), "");
    for bin in ["../../../outside.js", "/etc/passwd", ""] {
        let manifest =
            json!({ "name": layout::PACKAGE, "version": "2.18.0", "bin": { "codex-acp": bin } });
        write(
            &layout::package_dir(dir.path()).join("package.json"),
            &manifest.to_string(),
        );
        assert_eq!(layout::entrypoint(dir.path(), "2.18.0"), None, "{bin}");
    }
}

#[tokio::test]
async fn the_bundled_codex_follows_the_last_launch() {
    let c = cache(Mode::Ok);
    assert_eq!(c.installs.bundled_codex(), None);
    c.seed("2.18.0", 1);
    let newest = layout::bundled_codex_path_for_test(&c.root().join("2.18.0"));
    assert_eq!(c.installs.bundled_codex(), Some(newest.clone()));
    c.launch("2.16.0").await;
    let launched = layout::bundled_codex_path_for_test(&c.root().join("2.16.0"));
    // Another process on the same state dir finds it.
    let other = CodexInstalls::system(&c.dir.path().join("state"));
    assert_eq!(other.bundled_codex(), Some(launched));
    fs::remove_dir_all(c.root().join("2.16.0")).unwrap();
    assert_eq!(other.bundled_codex(), Some(newest));
}

#[tokio::test]
async fn a_direct_launch_is_remembered() {
    let c = cache(Mode::Ok);
    let prefix = c.dir.path().join("global");
    fake_install(&prefix, "2.18.0");
    let entry = layout::package_dir(&prefix).join("dist/index.js");
    let mut config = npx(&[entry.to_str().unwrap()]);
    config.command = "node".to_string();
    c.installs.prepare_launch(&mut config, Some(&c.path)).await;
    assert_eq!(config.command, "node");
    let found = c.installs.bundled_codex().unwrap();
    assert_eq!(
        fs::canonicalize(found).unwrap(),
        fs::canonicalize(layout::bundled_codex_path_for_test(&prefix)).unwrap()
    );
}

#[test]
fn the_npx_cache_entry_matches_libnpmexec() {
    let dir = npx_cache_package("@agentclientprotocol/codex-acp@2.13.0").unwrap();
    let entry = dir.ancestors().nth(3).unwrap();
    let hash = entry.file_name().unwrap().to_str().unwrap();
    assert_eq!(hash, "3ffa4a2c1859bbfd");
    assert_eq!(entry.parent().unwrap().file_name().unwrap(), "_npx");
}

#[test]
fn codex_on_path_wins_over_the_bundled_one() {
    use crate::acp::codex_agent::bundled_cli::fallback_in;
    let c = cache(Mode::Ok);
    let empty = c.dir.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let empty = empty.to_str().unwrap();
    assert_eq!(fallback_in(&c.installs, empty), None);
    c.seed("2.18.0", 0);
    assert!(fallback_in(&c.installs, empty).is_some());
    let name = if cfg!(windows) { "codex.exe" } else { "codex" };
    write(&Path::new(empty).join(name), "");
    assert_eq!(fallback_in(&c.installs, empty), None);
}

/// Real install from the npm registry. Run by hand:
/// `TROUPE_CODEX_INSTALL_DIR=/tmp/x cargo test --lib manual_real_install -- --ignored --nocapture`
#[tokio::test]
#[ignore = "downloads codex-acp from the npm registry"]
async fn manual_real_install() {
    let state = PathBuf::from(std::env::var("TROUPE_CODEX_INSTALL_DIR").unwrap());
    let installs = CodexInstalls::system(&state);
    let version = catalog_version().unwrap();
    let spec = format!("{}@{version}", layout::PACKAGE);
    for round in ["first", "second"] {
        let mut config = npx(&["-y", &spec]);
        let started = Instant::now();
        installs.prepare_launch(&mut config, None).await;
        println!("{round} launch prepared in {:?}", started.elapsed());
        println!("command: {} {:?}", config.command, config.args);
        assert_ne!(config.command, "npx");
        let output = std::process::Command::new(&config.command)
            .args(&config.args)
            .arg("--version")
            .output()
            .unwrap();
        println!("{}", String::from_utf8_lossy(&output.stdout).trim());
        assert!(output.status.success());
    }
    let codex = installs.bundled_codex().unwrap();
    println!("bundled codex: {}", codex.display());
    let output = std::process::Command::new(codex)
        .arg("--version")
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&output.stdout).trim());
    assert!(output.status.success());
}
