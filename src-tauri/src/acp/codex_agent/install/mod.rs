//! Managed install of the pinned codex-acp npm package.
//!
//! Clients launch `npx -y @agentclientprotocol/codex-acp@X.Y.Z`. The first
//! `npx` run downloads several hundred megabytes inside the `initialize`
//! budget. The host instead installs that exact version once into its state
//! directory, before the agent starts and with its own budget, and launches
//! the installed entry point. The catalog and the client's launch config do
//! not change. When the install fails, the `npx` launch stays as it was.

mod layout;
mod npm;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use parking_lot::Mutex;
use sha2::{Digest, Sha512};
use tokio::sync::watch;

use crate::acp::config::AgentConfig;
pub(crate) use npm::PackageInstaller;

/// Time one install may take. It runs before the agent process starts, so it
/// does not use the `initialize` budget.
const INSTALL_BUDGET: Duration = Duration::from_secs(15 * 60);
/// After a failed install, launches of that version go straight to `npx` for
/// this long.
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
/// Versions kept besides the one in use, most recently used first.
const KEPT_OTHER_VERSIONS: usize = 1;
/// A version used this recently is never removed: an agent may run from it.
const MIN_IDLE: Duration = Duration::from_secs(24 * 60 * 60);
const LOCK_POLL: Duration = Duration::from_millis(200);

/// `Some(entry point)` once an install attempt ended; `Some(None)` failed.
type Outcome = watch::Receiver<Option<Option<PathBuf>>>;

#[derive(Default)]
struct State {
    inflight: HashMap<String, Outcome>,
    failed: HashMap<String, Instant>,
    /// Versions this process launched. Never removed while it runs.
    used: HashSet<String>,
    /// Old versions were pruned in this process.
    pruned: bool,
}

struct Inner {
    root: PathBuf,
    installer: Arc<dyn PackageInstaller>,
    budget: Duration,
    retry_after: Duration,
    state: Mutex<State>,
    /// One install at a time in this process.
    gate: tokio::sync::Mutex<()>,
}

/// The managed codex-acp installs of one host state directory.
#[derive(Clone)]
pub(crate) struct CodexInstalls {
    inner: Arc<Inner>,
}

/// A launch the managed install can serve.
struct NpxLaunch<'a> {
    spec: &'a str,
    version: &'a str,
    rest: &'a [String],
}

fn is_npx(command: &str) -> bool {
    let base = command
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    ["npx", "npx.cmd", "npx.exe"]
        .iter()
        .any(|name| base.eq_ignore_ascii_case(name))
}

/// `npx [-y] @agentclientprotocol/codex-acp@X.Y.Z [args...]`. Any other npx
/// option changes what npx does, so that launch is left to npx.
fn parse_launch(config: &AgentConfig) -> Option<NpxLaunch<'_>> {
    if !is_npx(&config.command) {
        return None;
    }
    let flags = config
        .args
        .iter()
        .take_while(|arg| matches!(arg.as_str(), "-y" | "--yes"))
        .count();
    let (spec, rest) = config.args[flags..].split_first()?;
    let version = layout::pinned_version(spec)?;
    let rest = match rest.split_first() {
        Some((first, tail)) if first == "--" => tail,
        _ => rest,
    };
    Some(NpxLaunch {
        spec,
        version,
        rest,
    })
}

/// Whether the project env changes where npm gets packages. Such a launch
/// stays with npx, which honors that env.
fn has_npm_env(config: &AgentConfig) -> bool {
    config
        .env
        .keys()
        .any(|key| key.to_ascii_lowercase().starts_with("npm_config_"))
}

/// The PATH the spawned agent gets.
fn launch_path(project_path: Option<&str>) -> String {
    let mut env = HashMap::new();
    if let Some(path) = project_path {
        env.insert("PATH".to_string(), path.to_string());
    }
    crate::pty::env_refresh::apply_fresh_path(&mut env);
    env.into_iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("path"))
        .map(|(_, value)| value)
        .unwrap_or_else(|| std::env::var("PATH").unwrap_or_default())
}

/// The codex-acp package directory that holds `entry`.
fn enclosing_package(entry: &Path) -> Option<PathBuf> {
    if !entry.is_absolute() {
        return None;
    }
    let resolved = fs::canonicalize(entry).ok()?;
    resolved
        .ancestors()
        .skip(1)
        .take(6)
        .find(|dir| layout::installed_version(dir).is_some())
        .map(Path::to_path_buf)
}

/// The package directory of a launch that runs an installed adapter directly.
fn direct_package(config: &AgentConfig) -> Option<PathBuf> {
    std::iter::once(&config.command)
        .chain(config.args.first())
        .find_map(|arg| enclosing_package(Path::new(arg)))
}

/// The version of codex-acp that `config` launches, when known.
pub(crate) fn launch_version(config: &AgentConfig) -> Option<(u64, u64, u64)> {
    if let Some(launch) = parse_launch(config) {
        return layout::parse_version(launch.version);
    }
    layout::parse_version(&layout::installed_version(&direct_package(config)?)?)
}

/// Where npx keeps the package of `spec` (libnpmexec names the entry by the
/// first 16 hex digits of the spec's SHA-512).
fn npx_cache_package(spec: &str) -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let cache = var("npm_config_cache")
        .or_else(|| var("NPM_CONFIG_CACHE"))
        .or_else(|| {
            if cfg!(windows) {
                var("LOCALAPPDATA").map(|dir| dir.join("npm-cache"))
            } else {
                var("HOME").map(|dir| dir.join(".npm"))
            }
        })?;
    let hash: String = Sha512::digest(spec.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Some(layout::package_dir(&cache.join("_npx").join(hash)))
}

fn create_root(root: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(root)
}

impl CodexInstalls {
    /// The installs under `state_dir`, using the host's npm.
    pub(crate) fn system(state_dir: &Path) -> Self {
        Self::new(
            state_dir,
            Arc::new(npm::SystemNpm),
            INSTALL_BUDGET,
            RETRY_AFTER,
        )
    }

    fn new(
        state_dir: &Path,
        installer: Arc<dyn PackageInstaller>,
        budget: Duration,
        retry_after: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                root: layout::root_in(state_dir),
                installer,
                budget,
                retry_after,
                state: Mutex::default(),
                gate: tokio::sync::Mutex::new(()),
            }),
        }
    }

    /// Point a pinned npx launch at the managed install, installing it first
    /// when needed. On any failure `config` is unchanged. `project_path` is
    /// the expanded project `PATH`.
    pub(crate) async fn prepare_launch(
        &self,
        config: &mut AgentConfig,
        project_path: Option<&str>,
    ) {
        let root = &self.inner.root;
        let Some(launch) = parse_launch(config) else {
            if let Some(dir) = direct_package(config) {
                layout::record_last_launch(root, &dir);
            }
            return;
        };
        let (spec, version) = (launch.spec.to_string(), launch.version.to_string());
        let rest = launch.rest.to_vec();
        let fallback = || {
            if let Some(dir) = npx_cache_package(&spec) {
                layout::record_last_launch(root, &dir);
            }
        };
        if has_npm_env(config) {
            log::info!("[codex-install] the project env sets npm options; using npx");
            fallback();
            return;
        }
        let path = launch_path(project_path);
        let node = crate::acp::config::resolve_runtime_executable("node", &path)
            .and_then(|node| node.to_str().map(str::to_string));
        let Some(node) = node else {
            log::warn!("[codex-install] node is not on PATH; using npx");
            fallback();
            return;
        };
        let entry = self
            .ensure(&version, &path)
            .await
            .and_then(|entry| entry.to_str().map(str::to_string));
        let Some(entry) = entry else {
            log::warn!("[codex-install] no managed install of {version}; using npx");
            fallback();
            return;
        };
        layout::record_last_launch(root, &layout::package_dir(&root.join(&version)));
        log::info!("[codex-install] launching the managed codex-acp {version}");
        config.command = node;
        config.args = std::iter::once(entry).chain(rest).collect();
    }

    /// The Codex executable bundled with the last launch or a managed install.
    pub(crate) fn bundled_codex(&self) -> Option<PathBuf> {
        layout::find_bundled_codex(&self.inner.root)
    }

    /// Install the version of the bundled catalog, for a command that needs
    /// Codex before any launch installed it.
    pub(crate) async fn install_catalog_version(&self) -> bool {
        let Some(version) = catalog_version() else {
            log::warn!("[codex-install] the bundled catalog pins no codex-acp version");
            return false;
        };
        self.ensure(&version, &launch_path(None)).await.is_some()
    }

    /// The entry point of `version`, installed when missing. Concurrent
    /// callers share one attempt. The attempt outlives a caller that stops
    /// waiting, so a retry finds the finished install.
    async fn ensure(&self, version: &str, path: &str) -> Option<PathBuf> {
        self.inner.state.lock().used.insert(version.to_string());
        if let Some(entry) = self.inner.ready(version) {
            layout::mark_used(&self.inner.root.join(version));
            self.inner.prune_once(version);
            return Some(entry);
        }
        let mut outcome = {
            let mut state = self.inner.state.lock();
            if let Some(outcome) = state.inflight.get(version) {
                outcome.clone()
            } else {
                if state
                    .failed
                    .get(version)
                    .is_some_and(|at| at.elapsed() < self.inner.retry_after)
                {
                    log::info!("[codex-install] {version} failed recently; not retrying yet");
                    return None;
                }
                let (sender, receiver) = watch::channel(None);
                state.inflight.insert(version.to_string(), receiver.clone());
                let inner = Arc::clone(&self.inner);
                let (version, path) = (version.to_string(), path.to_string());
                let attempt = Attempt { inner, version };
                tokio::spawn(async move {
                    let entry = attempt.inner.install(&attempt.version, &path).await;
                    {
                        let mut state = attempt.inner.state.lock();
                        if entry.is_some() {
                            state.failed.remove(&attempt.version);
                        } else {
                            state.failed.insert(attempt.version.clone(), Instant::now());
                        }
                    }
                    drop(attempt);
                    let _ = sender.send(Some(entry));
                });
                receiver
            }
        };
        let done = outcome.wait_for(Option::is_some).await.ok()?;
        done.clone().flatten()
    }
}

/// Clears the in-flight mark even when the runtime drops the task.
struct Attempt {
    inner: Arc<Inner>,
    version: String,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.inner.state.lock().inflight.remove(&self.version);
    }
}

fn catalog_version() -> Option<String> {
    let catalog: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../src/renderer/assets/agent-icons/acp/agents.json"
    ))
    .ok()?;
    let agent = catalog
        .as_array()?
        .iter()
        .find(|agent| agent.get("id").and_then(|id| id.as_str()) == Some("codex-acp"))?;
    let spec = agent.pointer("/distribution/npx/package")?.as_str()?;
    layout::pinned_version(spec).map(str::to_string)
}

impl Inner {
    /// The entry point of a complete install of `version`.
    fn ready(&self, version: &str) -> Option<PathBuf> {
        complete_entrypoint(&self.root.join(version), version)
    }

    async fn install(&self, version: &str, path: &str) -> Option<PathBuf> {
        let _gate = self.gate.lock().await;
        if let Some(entry) = self.ready(version) {
            return Some(entry);
        }
        let started = Instant::now();
        log::info!(
            "[codex-install] installing codex-acp {version} (budget {}s)",
            self.budget.as_secs()
        );
        let result = tokio::time::timeout(self.budget, self.install_locked(version, path))
            .await
            .unwrap_or_else(|_| Err(format!("timed out after {}s", self.budget.as_secs())));
        match result {
            Ok(entry) => {
                log::info!(
                    "[codex-install] installed codex-acp {version} in {} ms",
                    started.elapsed().as_millis()
                );
                Some(entry)
            }
            Err(reason) => {
                log::warn!("[codex-install] install of codex-acp {version} failed: {reason}");
                None
            }
        }
    }

    async fn install_locked(&self, version: &str, path: &str) -> Result<PathBuf, String> {
        let io_error = |what: &str, error: io::Error| format!("{what} ({:?})", error.kind());
        create_root(&self.root).map_err(|e| io_error("could not create the cache", e))?;
        let _lock = self
            .lock_file()
            .await
            .map_err(|e| io_error("could not lock the cache", e))?;
        // Another process may have installed it while this one waited.
        if let Some(entry) = self.ready(version) {
            return Ok(entry);
        }
        self.remove_stale_staging().await;

        let staging = Staging(self.staging_dir());
        let stage = staging.0.join("stage");
        fs::create_dir_all(&stage).map_err(|e| io_error("could not create staging", e))?;
        // An own manifest keeps npm from adopting a parent project.
        fs::write(stage.join("package.json"), b"{\"private\":true}\n")
            .map_err(|e| io_error("could not write staging", e))?;
        let spec = format!("{}@{version}", layout::PACKAGE);
        self.installer.install(&stage, &spec, path).await?;
        if complete_entrypoint(&stage, version).is_none() {
            return Err("the installed package is incomplete or unexpected".to_string());
        }
        layout::mark_used(&stage);

        let target = self.root.join(version);
        if fs::symlink_metadata(&target).is_ok() {
            // A damaged install of this version.
            fs::rename(&target, staging.0.join("damaged"))
                .map_err(|e| io_error("could not move a damaged install", e))?;
        }
        fs::rename(&stage, &target).map_err(|e| io_error("could not activate", e))?;
        self.remove_old_versions(version, &staging.0);
        self.ready(version)
            .ok_or_else(|| "the activated install is missing".to_string())
    }

    async fn lock_file(&self) -> io::Result<fs::File> {
        let file = open_lock(&self.root)?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(fs::TryLockError::WouldBlock) => tokio::time::sleep(LOCK_POLL).await,
                Err(fs::TryLockError::Error(error)) => return Err(error),
            }
        }
    }

    /// Remove staging left by a stopped process. Call with the lock held.
    async fn remove_stale_staging(&self) {
        let root = self.root.clone();
        let _ = tokio::task::spawn_blocking(move || {
            for entry in fs::read_dir(&root).into_iter().flatten().flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(layout::STAGING_PREFIX)
                {
                    remove_tree(&entry.path());
                }
            }
        })
        .await;
    }

    /// Prune old versions once per process, unless an install is running.
    fn prune_once(&self, current: &str) {
        if std::mem::replace(&mut self.state.lock().pruned, true) {
            return;
        }
        if layout::installed(&self.root).len() <= KEPT_OTHER_VERSIONS + 1 {
            return;
        }
        let Ok(_gate) = self.gate.try_lock() else {
            return;
        };
        let Ok(lock) = open_lock(&self.root) else {
            return;
        };
        if lock.try_lock().is_err() {
            return;
        }
        let trash = Staging(self.staging_dir());
        if fs::create_dir_all(&trash.0).is_ok() {
            self.remove_old_versions(current, &trash.0);
        }
    }

    fn staging_dir(&self) -> PathBuf {
        self.root.join(format!(
            "{}{}",
            layout::STAGING_PREFIX,
            uuid::Uuid::new_v4()
        ))
    }

    /// Move versions beyond the kept ones into `trash`, which is deleted
    /// afterwards. Versions in use or used recently stay.
    fn remove_old_versions(&self, current: &str, trash: &Path) {
        let used = self.state.lock().used.clone();
        let others = layout::installed(&self.root)
            .into_iter()
            .filter(|(version, _)| version != current);
        for (version, last_used) in others.skip(KEPT_OTHER_VERSIONS) {
            let idle = SystemTime::now()
                .duration_since(last_used)
                .unwrap_or_default();
            if used.contains(&version) || idle < MIN_IDLE {
                continue;
            }
            match fs::rename(
                self.root.join(&version),
                trash.join(format!("old-{version}")),
            ) {
                Ok(()) => log::info!("[codex-install] removed old codex-acp {version}"),
                Err(error) => log::warn!(
                    "[codex-install] could not remove old codex-acp {version} ({:?})",
                    error.kind()
                ),
            }
        }
    }
}

fn open_lock(root: &Path) -> io::Result<fs::File> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(layout::LOCK_FILE))
}

/// The entry point when the install is whole, bundled Codex included.
fn complete_entrypoint(prefix: &Path, version: &str) -> Option<PathBuf> {
    let entry = layout::entrypoint(prefix, version)?;
    if layout::bundles_codex(prefix)
        && layout::bundled_codex(&layout::package_dir(prefix)).is_none()
    {
        return None;
    }
    Some(entry)
}

fn remove_tree(dir: &Path) {
    if let Err(error) = fs::remove_dir_all(dir) {
        if error.kind() != io::ErrorKind::NotFound {
            log::warn!(
                "[codex-install] could not remove a temporary directory ({:?})",
                error.kind()
            );
        }
    }
}

/// A staging directory removed on every exit, also when the budget runs out.
struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        let dir = std::mem::take(&mut self.0);
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn_blocking(move || remove_tree(&dir));
            }
            Err(_) => remove_tree(&dir),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
