//! Hands this desktop app off to the Rune desktop app (`troupe-rune`) and back, per device.
//!
//! One file, `<data dir>/ui-choice.json` = `{client, runeVersion, failedStarts}`, holds the
//! choice. Startup reads it before Tauri builds anything: with `client: "rune"` and an
//! install under `<data dir>/rune/<version>/`, it starts `troupe-rune` (with this exe in
//! `TROUPE_CLASSIC_EXE`, so Rune can switch back) and exits without a window. Rune and its
//! `troupe-server` take the data-dir lock this app would hold, so the two never run at once.
//!
//! A Rune start that ends within [`FAST_EXIT`] with a failure counts in `failedStarts`; two in
//! a row set `client: "react"` and this app opens with a toast. After each failed start the
//! handoff waits for the data dir's lock to be free, since a crashed Rune's `troupe-server`
//! holds it until it notices and stops. A newer install from the
//! background update is tried first and becomes the version once it starts; the version before
//! it stays until then. `--classic`, or Shift held on start (macOS, Windows), opens this app
//! and leaves the choice alone. Every step reads the file and writes it whole, so a repeat is
//! harmless.

pub mod install;

#[cfg(test)]
mod tests;

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub const CHOICE_FILE: &str = "ui-choice.json";
/// The installs' folder under the data dir.
pub const RUNE_DIR: &str = "rune";
/// The handoff's own log, beside the installs (Tauri's logger does not exist yet at startup).
const LOG_FILE: &str = "handoff.log";
/// A Rune start that ends sooner than this with a failure counts as a failed start.
pub const FAST_EXIT: Duration = Duration::from_secs(10);
/// Failed starts in a row that send the choice back to React.
pub const MAX_FAILED_STARTS: u32 = 2;
/// The env var Rune reads to switch back.
pub const CLASSIC_EXE_ENV: &str = "TROUPE_CLASSIC_EXE";
/// Set on a start that follows a quit (this app's switch to Rune, or Rune's switch back): wait
/// for the quitting host to let go of the data dir first.
const WAIT_UNLOCK_ENV: &str = "TROUPE_RUNE_HANDOFF_WAIT";
const WAIT_UNLOCK: Duration = Duration::from_secs(15);
/// How long the startup process stays (windowless) to finish a background update.
const UPDATE_GRACE: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    #[default]
    React,
    Rune,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiChoice {
    #[serde(default, deserialize_with = "client_or_react")]
    pub client: Client,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rune_version: Option<String>,
    #[serde(default)]
    pub failed_starts: u32,
}

/// An unknown client reads as React, the default.
fn client_or_react<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Client, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(match value.as_str() {
        Some("rune") => Client::Rune,
        _ => Client::React,
    })
}

pub fn choice_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CHOICE_FILE)
}

pub fn rune_root(data_dir: &Path) -> PathBuf {
    data_dir.join(RUNE_DIR)
}

/// The choice; a missing or unreadable file is the default (React).
pub fn read_choice(data_dir: &Path) -> UiChoice {
    fs::read(choice_path(data_dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Writes the whole choice through a temp file and a rename.
pub fn write_choice(data_dir: &Path, choice: &UiChoice) -> std::io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let tmp = data_dir.join(format!("{CHOICE_FILE}.{}.tmp", std::process::id()));
    let mut file = fs::File::create(&tmp)?;
    file.write_all(&serde_json::to_vec_pretty(choice).map_err(std::io::Error::other)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, choice_path(data_dir)).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Tauri's `app_data_dir` for `identifier`: dirs' `data_dir` joined with it.
pub fn app_data_dir(identifier: &str) -> Option<PathBuf> {
    let env = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        env("APPDATA")?
    } else {
        match env("XDG_DATA_HOME") {
            Some(dir) => dir,
            None => env("HOME")?.join(".local/share"),
        }
    };
    Some(base.join(identifier))
}

pub(crate) fn log_line(data_dir: &Path, line: &str) {
    let _ = try_log_line(data_dir, line);
}

/// [`log_line`] for a caller that must know whether the line was written.
pub(crate) fn try_log_line(data_dir: &Path, line: &str) -> std::io::Result<()> {
    let dir = rune_root(data_dir);
    fs::create_dir_all(&dir)?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(LOG_FILE))?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    writeln!(file, "{secs} pid {} {line}", std::process::id())
}

/// Why this app opened instead of Rune, for the toast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// Rune ended at start twice in a row.
    Failed,
    /// The choice named Rune and no install was there.
    Missing,
}

impl Fallback {
    pub fn title(self) -> &'static str {
        match self {
            Fallback::Failed => "Rune failed to start",
            Fallback::Missing => "Rune is not installed",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Fallback::Failed => "It stopped twice as it opened, so Troupe opened the classic app. Try Rune again in Settings, Experimental.",
            Fallback::Missing => "Its files are gone from this computer, so Troupe opened the classic app. Install it again in Settings, Experimental.",
        }
    }
}

/// A started Rune process, as the handoff watches it.
pub trait Running {
    /// Waits up to `limit`. `Some(success)` once the process ended, `None` while it runs.
    fn wait_for(&mut self, limit: Duration) -> Option<bool>;
}

/// Starts Rune.
pub trait Spawner {
    fn spawn(&mut self, exe: &Path) -> std::io::Result<Box<dyn Running>>;
}

struct OsChild(std::process::Child);

impl Running for OsChild {
    fn wait_for(&mut self, limit: Duration) -> Option<bool> {
        let deadline = Instant::now() + limit;
        loop {
            match self.0.try_wait() {
                Ok(Some(status)) => return Some(status.success()),
                Ok(None) if Instant::now() >= deadline => return None,
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => return Some(false),
            }
        }
    }
}

/// Starts `troupe-rune` from its install folder, detached from this process's stdio.
pub struct OsSpawner {
    pub classic_exe: Option<PathBuf>,
}

impl Spawner for OsSpawner {
    fn spawn(&mut self, exe: &Path) -> std::io::Result<Box<dyn Running>> {
        let mut command = Command::new(exe);
        if let Some(dir) = exe.parent() {
            command.current_dir(dir);
        }
        if let Some(classic) = &self.classic_exe {
            command.env(CLASSIC_EXE_ENV, classic);
        }
        command
            .env_remove(WAIT_UNLOCK_ENV)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Ok(Box::new(OsChild(command.spawn()?)))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Rune runs (or a running Rune took the launch); this process ends.
    HandedOff { version: String },
    /// Open this app; `Some` names why it opened instead of Rune.
    OpenReact(Option<Fallback>),
}

/// The handoff for a start with `choice` read from `data_dir`: start the newest install,
/// watch it for `fast_exit`, retry or fall back. Writes the choice as it learns.
pub fn hand_off(data_dir: &Path, spawner: &mut dyn Spawner, fast_exit: Duration) -> Outcome {
    let mut choice = read_choice(data_dir);
    if choice.client != Client::Rune {
        return Outcome::OpenReact(None);
    }
    let root = rune_root(data_dir);
    loop {
        let installs = install::installed_versions(&root);
        // The newest install first: a background update becomes the version once it starts.
        let Some(version) = installs.first().cloned() else {
            log_line(data_dir, "no Rune install; opening the classic app");
            choice.client = Client::React;
            choice.failed_starts = 0;
            let _ = write_choice(data_dir, &choice);
            return Outcome::OpenReact(Some(Fallback::Missing));
        };
        let exe = root.join(&version).join(install::rune_exe_name());
        let started = Instant::now();
        let ended = match spawner.spawn(&exe) {
            Ok(mut child) => child.wait_for(fast_exit),
            Err(e) => {
                log_line(
                    data_dir,
                    &format!("cannot start Rune {version}: {}", e.kind()),
                );
                Some(false)
            }
        };
        match ended {
            // Still running after the window, or it ended cleanly (a running Rune took the
            // launch and focused itself).
            None | Some(true) => {
                let promoted = ended.is_none();
                log_line(
                    data_dir,
                    &format!(
                        "Rune {version} {} after {} ms",
                        if promoted {
                            "runs"
                        } else {
                            "handed the launch to a running Rune"
                        },
                        started.elapsed().as_millis()
                    ),
                );
                if promoted {
                    choice.rune_version = Some(version.clone());
                    choice.failed_starts = 0;
                    let _ = write_choice(data_dir, &choice);
                    install::remove_other_versions(&root, &version);
                }
                return Outcome::HandedOff { version };
            }
            Some(false) => {
                choice.failed_starts += 1;
                log_line(
                    data_dir,
                    &format!(
                        "Rune {version} failed at start ({} in a row)",
                        choice.failed_starts
                    ),
                );
                // A Rune that crashed leaves the `troupe-server` it spawned holding the data
                // dir until that server sees its parent gone and stops. Neither the next Rune
                // start nor this app can take the lock before then (#2645).
                let waited = Instant::now();
                let freed = wait_for_unlock(data_dir, WAIT_UNLOCK);
                if waited.elapsed() >= UNLOCK_POLL {
                    let how = if freed {
                        "released"
                    } else {
                        "still held; giving up"
                    };
                    log_line(
                        data_dir,
                        &format!(
                            "waited {} ms for Rune's server to release the data dir ({how})",
                            waited.elapsed().as_millis()
                        ),
                    );
                }
                let previous = choice.rune_version.clone();
                if previous.as_deref() != Some(version.as_str()) && installs.len() > 1 {
                    // A new install that fails at start goes; the version before it stays.
                    let _ = fs::remove_dir_all(root.join(&version));
                }
                if choice.failed_starts >= MAX_FAILED_STARTS {
                    choice.client = Client::React;
                    choice.failed_starts = 0;
                    let _ = write_choice(data_dir, &choice);
                    return Outcome::OpenReact(Some(Fallback::Failed));
                }
                let _ = write_choice(data_dir, &choice);
            }
        }
    }
}

/// Whether the user asked for this app on this start: `--classic`, or Shift held.
fn classic_requested() -> bool {
    std::env::args().skip(1).any(|a| a == "--classic") || shift_held()
}

#[cfg(target_os = "macos")]
fn shift_held() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceFlagsState(state_id: i32) -> u64;
    }
    const COMBINED_SESSION_STATE: i32 = 0;
    const SHIFT_MASK: u64 = 0x0002_0000;
    // SAFETY: a read of the current modifier flags; no pointers.
    unsafe { CGEventSourceFlagsState(COMBINED_SESSION_STATE) & SHIFT_MASK != 0 }
}

#[cfg(windows)]
fn shift_held() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
    }
    const VK_SHIFT: i32 = 0x10;
    // SAFETY: a read of one key's state; no pointers.
    unsafe { GetAsyncKeyState(VK_SHIFT) < 0 }
}

/// Linux has no display-independent key state before a window exists; `--classic` covers it.
#[cfg(not(any(target_os = "macos", windows)))]
fn shift_held() -> bool {
    false
}

/// How often [`wait_for_unlock`] probes the data dir's lock.
const UNLOCK_POLL: Duration = Duration::from_millis(100);

/// Waits until no host holds `data_dir` (a quitting app or Rune's server), up to `limit`.
/// False when a host still holds it at the limit.
fn wait_for_unlock(data_dir: &Path, limit: Duration) -> bool {
    if !data_dir.is_dir() {
        return true;
    }
    let deadline = Instant::now() + limit;
    loop {
        let mut probe = crate::data_lock::DataLocks::new();
        match probe.lock_dir(data_dir) {
            Err(e) if e.is_busy() && Instant::now() < deadline => {
                std::thread::sleep(UNLOCK_POLL);
            }
            Err(e) if e.is_busy() => return false,
            _ => return true,
        }
    }
}

static FALLBACK: Mutex<Option<Fallback>> = Mutex::new(None);
static DATA_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// What `run()` does next.
pub enum Startup {
    OpenReact,
    Exit,
}

/// The startup step, before Tauri builds anything. `identifier` and `pubkey` come from the
/// app's config.
pub fn at_startup(identifier: &str, pubkey: Option<&str>) -> Startup {
    if let Some(key) = pubkey {
        install::set_public_key(key);
    }
    let Some(data_dir) = app_data_dir(identifier) else {
        return Startup::OpenReact;
    };
    *DATA_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(data_dir.clone());
    if std::env::var_os(WAIT_UNLOCK_ENV).is_some() {
        // Not for this app's own children (terminals, agents).
        std::env::remove_var(WAIT_UNLOCK_ENV);
        wait_for_unlock(&data_dir, WAIT_UNLOCK);
    }
    // A missing file is the common start; this is the only work it costs.
    if read_choice(&data_dir).client != Client::Rune {
        return Startup::OpenReact;
    }
    if classic_requested() {
        log_line(
            &data_dir,
            "classic app requested on start; the choice stays rune",
        );
        return Startup::OpenReact;
    }
    let update = {
        let data_dir = data_dir.clone();
        std::thread::spawn(move || update_in_background(&data_dir))
    };
    let mut spawner = OsSpawner {
        classic_exe: std::env::current_exe().ok(),
    };
    match hand_off(&data_dir, &mut spawner, FAST_EXIT) {
        Outcome::HandedOff { version } => {
            log::info!("[rune-handoff] Rune {version} took the start");
            let deadline = Instant::now() + UPDATE_GRACE;
            while !update.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(200));
            }
            Startup::Exit
        }
        Outcome::OpenReact(fallback) => {
            *FALLBACK.lock().unwrap_or_else(|e| e.into_inner()) = fallback;
            Startup::OpenReact
        }
    }
}

/// Fetches a newer archive than the newest install, for the next start to run.
fn update_in_background(data_dir: &Path) {
    let root = rune_root(data_dir);
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(_) => return,
    };
    let source = install::Source::from_env();
    let result = runtime.block_on(async {
        let platform = install::platform_key().ok_or_else(|| anyhow::anyhow!("no platform"))?;
        let manifest = install::fetch_manifest(&source).await?;
        let newest = install::installed_versions(&root).into_iter().next();
        if newest
            .as_deref()
            .is_some_and(|v| !crate::server_update::is_newer(&manifest.version, v))
        {
            return Ok(None);
        }
        let asset = manifest.asset(platform)?.clone();
        let key = install::public_key()?;
        let bytes = install::fetch_archive(&source, &asset).await?;
        install::install(&root, &manifest.version, &asset, &bytes, &key)?;
        Ok::<_, anyhow::Error>(Some(manifest.version))
    });
    match result {
        Ok(Some(version)) => log_line(
            data_dir,
            &format!("update: Rune {version} installed for the next start"),
        ),
        Ok(None) => log_line(data_dir, "update: no newer Rune"),
        Err(e) => log_line(data_dir, &format!("update failed: {e:#}")),
    }
}

fn data_dir() -> Result<PathBuf, String> {
    DATA_DIR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or_else(|| "the data folder is unknown".to_owned())
}

/// Nightly and stable builds (the `rune-web` feature) offer Rune; `TROUPE_RUNE_HANDOFF=1` does too, for
/// local builds.
pub fn available() -> bool {
    install::platform_key().is_some()
        && (cfg!(feature = "rune-web")
            || crate::brand_env::value("RUNE_HANDOFF").is_some_and(|v| v.trim() == "1"))
}

static RELAUNCH: AtomicBool = AtomicBool::new(false);

/// Whether the app's exit should start it again for the handoff.
pub fn relaunch_requested() -> bool {
    RELAUNCH.load(Ordering::SeqCst)
}

/// Starts this exe again (no arguments, so a `--classic` start does not stick) to run the
/// handoff once this process lets go of the data dir.
pub fn relaunch() {
    let Ok(exe) = std::env::current_exe() else {
        log::error!("[rune-handoff] cannot find this app's exe to relaunch");
        return;
    };
    match Command::new(exe)
        .env(WAIT_UNLOCK_ENV, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(_) => log::info!("[rune-handoff] relaunched to hand off to Rune"),
        Err(e) => log::error!("[rune-handoff] relaunch failed: {e}"),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffStatus {
    pub available: bool,
    pub client: Client,
    pub installed_version: Option<String>,
}

#[tauri::command]
pub fn rune_handoff_status() -> Result<HandoffStatus, String> {
    let data_dir = data_dir()?;
    let choice = read_choice(&data_dir);
    Ok(HandoffStatus {
        available: available(),
        client: choice.client,
        installed_version: install::installed_versions(&rune_root(&data_dir))
            .into_iter()
            .next(),
    })
}

#[derive(Serialize)]
pub struct HandoffNotice {
    pub title: &'static str,
    pub description: &'static str,
}

/// The fallback toast's text, once.
#[tauri::command]
pub fn rune_handoff_take_notice() -> Option<HandoffNotice> {
    FALLBACK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .map(|f| HandoffNotice {
            title: f.title(),
            description: f.message(),
        })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub received: u64,
    pub total: u64,
}

/// The running install's download: bytes so far and the archive's size (0 when unknown).
#[tauri::command]
pub fn rune_handoff_progress() -> InstallProgress {
    let (received, total) = install::progress();
    InstallProgress { received, total }
}

/// Downloads, verifies and unpacks the nightly Rune archive. Returns its version.
#[tauri::command]
pub async fn rune_handoff_install() -> Result<String, String> {
    if !available() {
        return Err("Rune is not offered on this build".into());
    }
    let root = rune_root(&data_dir()?);
    let (version, installed) = install::fetch_and_install(&root, &install::Source::from_env())
        .await
        .map_err(|e| {
            log::warn!("[rune-handoff] install failed: {e:#}");
            format!("{e:#}")
        })?;
    log::info!("[rune-handoff] Rune {version} {installed:?}");
    Ok(version)
}

/// Sets `client: rune`, then quits through the normal exit cleanup and starts again, which hands
/// off to Rune.
#[tauri::command]
pub fn rune_handoff_switch(app: tauri::AppHandle) -> Result<(), String> {
    let data_dir = data_dir()?;
    if install::installed_versions(&rune_root(&data_dir)).is_empty() {
        return Err("Rune is not installed yet".into());
    }
    let mut choice = read_choice(&data_dir);
    choice.client = Client::Rune;
    choice.failed_starts = 0;
    write_choice(&data_dir, &choice).map_err(|e| format!("cannot save the choice: {e}"))?;
    if crate::exit_cleanup_in_progress() {
        return Err("Troupe is already quitting".into());
    }
    RELAUNCH.store(true, Ordering::SeqCst);
    log::info!("[rune-handoff] switching to Rune");
    app.exit(0);
    Ok(())
}
