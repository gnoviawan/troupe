//! Hands this desktop app off to the Rune desktop app (`troupe-rune`) and back, per device.
//!
//! One file, `<data dir>/ui-choice.json` =
//! `{client?, runeVersion?, failedStarts, remoteDefault?}`, holds the choice.
//! Startup reads it before Tauri builds anything, and one pure function, [`effective`], decides
//! the start: an explicit `client` wins, else the cached `remoteDefault` kill switch, else the
//! build's default (Rune on builds with the `rune-web` feature). On stable, Rune runs only from
//! the install under `<data dir>/rune/<version>/` whose version equals this app's; on nightly
//! the newest install that has not failed runs, so Rune's own update to a newer version takes
//! the next start. Once Rune runs, older installs go. Then it starts `troupe-rune` (with this
//! exe in `TROUPE_CLASSIC_EXE`, so Rune can switch back) and exits without a window. Rune and
//! its `troupe-server` take the data-dir lock this app would hold, so the two never run at once.
//! With no matching install this app opens and fetches it in the background, writing no choice.
//! Fetches read the Rune manifest of this build, whatever the updater's channel setting says: a
//! stable build the immutable `rune-stable.json` of its own release, a nightly build
//! `rune-nightly.json`. Each background fetch caches the
//! manifest's `defaultClient` (the fleet-wide kill switch) as `remoteDefault`.
//!
//! A Rune start that ends within [`FAST_EXIT`] with a failure counts in `failedStarts`; two in
//! a row mark that install failed (a `.failed` file in its folder), and only the newest failed
//! install is kept. A marked install is skipped and not fetched again: on nightly the next
//! older install is tried, else this app opens with a toast. A new version is tried by itself,
//! and "Use Rune" clears the marks. After each failed
//! start the handoff waits for the data dir's lock to be free, since a crashed Rune's
//! `troupe-server` holds it until it notices and stops.
//! `--classic`, or Shift held on start (macOS, Windows), opens this app and leaves the choice
//! alone. Every step reads the file and writes it whole, so a repeat is harmless.
//! `TROUPE_APPLY_UPDATE=1` (Rune's "Install and restart" in Classic mode) applies a shell
//! update with no window and starts again ([`apply_update`]).

pub mod apply_update;
mod choice;
pub mod install;

pub use choice::*;

#[cfg(test)]
mod apply_update_tests;
#[cfg(test)]
mod choice_tests;
#[cfg(test)]
mod tests;

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

pub const CHOICE_FILE: &str = "ui-choice.json";
/// The installs' folder under the data dir.
pub const RUNE_DIR: &str = "rune";
/// The handoff's own log, beside the installs (Tauri's logger does not exist yet at startup).
const LOG_FILE: &str = "handoff.log";
/// A Rune start that ends sooner than this with a failure counts as a failed start.
pub const FAST_EXIT: Duration = Duration::from_secs(10);
/// Failed starts in a row that mark the version failed and open the classic app.
pub const MAX_FAILED_STARTS: u32 = 2;
/// The env var Rune reads to switch back.
pub const CLASSIC_EXE_ENV: &str = "TROUPE_CLASSIC_EXE";
/// This app's version, set on every Rune start: Rune in Classic mode compares the shell's feed
/// against it, as the update start (`apply_update`) does, not against its own version.
pub const CLASSIC_VERSION_ENV: &str = "TROUPE_CLASSIC_VERSION";
/// Set on a start that follows a quit (this app's switch to Rune, or Rune's switch back): wait
/// for the quitting host to let go of the data dir first.
const WAIT_UNLOCK_ENV: &str = "TROUPE_RUNE_HANDOFF_WAIT";
const WAIT_UNLOCK: Duration = Duration::from_secs(15);
/// How long the startup process stays (windowless) to finish a background update.
const UPDATE_GRACE: Duration = Duration::from_secs(600);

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

/// Why this app opened instead of Rune, for the toast. A missing install is no fallback: the
/// start is [`Effective::ClassicFetchingRune`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// Rune ended at start twice in a row.
    Failed,
}

impl Fallback {
    pub fn title(self) -> &'static str {
        match self {
            Fallback::Failed => "Rune failed to start",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Fallback::Failed => "It stopped twice as it opened, so Troupe opened the classic app. Try Rune again in Settings, Experimental.",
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

impl OsSpawner {
    /// The start of `exe`: its folder, this app's exe and version, detached stdio.
    pub fn command(&self, exe: &Path) -> Command {
        let mut command = Command::new(exe);
        if let Some(dir) = exe.parent() {
            command.current_dir(dir);
        }
        if let Some(classic) = &self.classic_exe {
            command.env(CLASSIC_EXE_ENV, classic);
        }
        command
            .env(CLASSIC_VERSION_ENV, env!("CARGO_PKG_VERSION"))
            .env_remove(WAIT_UNLOCK_ENV)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }
}

impl Spawner for OsSpawner {
    fn spawn(&mut self, exe: &Path) -> std::io::Result<Box<dyn Running>> {
        Ok(Box::new(OsChild(self.command(exe).spawn()?)))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Rune runs (or a running Rune took the launch); this process ends.
    HandedOff { version: String },
    /// Open this app as `effective` says; `fallback` names a failure on this start, for the
    /// toast.
    OpenReact {
        effective: Effective,
        fallback: Option<Fallback>,
    },
}

/// The handoff for a start with the choice read from `data_dir`: start the install
/// [`effective`] picks, watch it for `fast_exit`, retry or fall back. Writes the choice as it
/// learns, never `client`, and only its own fields: the background fetch may cache
/// `remoteDefault` meanwhile.
pub fn hand_off(
    data_dir: &Path,
    shell: &Shell,
    spawner: &mut dyn Spawner,
    fast_exit: Duration,
) -> Outcome {
    let root = rune_root(data_dir);
    let mut fallback = None;
    // The failures of this pass: the loop also ends when the file cannot keep the count.
    let mut failed_now = 0;
    loop {
        let choice = read_choice(data_dir);
        let installs = install::installs(&root);
        let version = match effective(&choice, shell, &installs) {
            Effective::Rune(version) => version,
            other => {
                log_line(data_dir, &format!("opening the classic app: {other:?}"));
                return Outcome::OpenReact {
                    effective: other,
                    fallback,
                };
            }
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
                    let _ = update_choice(data_dir, |c| {
                        c.rune_version = Some(version.clone());
                        c.failed_starts = 0;
                    });
                    install::remove_older_versions(&root, &version);
                }
                return Outcome::HandedOff { version };
            }
            Some(false) => {
                let failed_starts = choice.failed_starts.max(failed_now) + 1;
                failed_now = failed_starts;
                log_line(
                    data_dir,
                    &format!("Rune {version} failed at start ({failed_starts} in a row)"),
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
                if failed_starts >= MAX_FAILED_STARTS {
                    failed_now = 0;
                    let _ = update_choice(data_dir, |c| c.failed_starts = 0);
                    fallback = Some(Fallback::Failed);
                    // The mark takes this install out of `effective`, so each pass tries an
                    // older one (nightly) until none is left. Without it the loop would rerun
                    // this one.
                    if let Err(e) = install::mark_failed(&root, &version) {
                        log_line(
                            data_dir,
                            &format!("cannot mark Rune {version} failed: {}", e.kind()),
                        );
                        return Outcome::OpenReact {
                            effective: Effective::ClassicAfterFailure,
                            fallback,
                        };
                    }
                    log_line(data_dir, &format!("Rune {version} marked failed"));
                    continue;
                }
                let _ = update_choice(data_dir, |c| c.failed_starts = failed_starts);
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
    /// `TROUPE_APPLY_UPDATE=1`: apply a shell update with no window, then start again
    /// ([`apply_update::run`]). The data dir is `None` when it cannot be found.
    ApplyUpdate {
        data_dir: Option<PathBuf>,
    },
}

/// The startup step, before Tauri builds anything. `identifier` and `pubkey` come from the
/// app's config.
pub fn at_startup(identifier: &str, pubkey: Option<&str>) -> Startup {
    // Read and cleared first, before any thread, so no child inherits it.
    let apply = apply_update::take_request();
    if let Some(key) = pubkey {
        install::set_public_key(key);
    }
    let Some(data_dir) = app_data_dir(identifier) else {
        if apply {
            return Startup::ApplyUpdate { data_dir: None };
        }
        return Startup::OpenReact;
    };
    *DATA_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(data_dir.clone());
    if std::env::var_os(WAIT_UNLOCK_ENV).is_some() {
        // Not for this app's own children (terminals, agents).
        std::env::remove_var(WAIT_UNLOCK_ENV);
        wait_for_unlock(&data_dir, WAIT_UNLOCK);
    }
    if apply {
        log_line(&data_dir, "applying a shell update before the start");
        return Startup::ApplyUpdate {
            data_dir: Some(data_dir),
        };
    }
    let shell = Shell::current();
    let installs = install::installs(&rune_root(&data_dir));
    let first = effective(&read_choice(&data_dir), &shell, &installs);
    *STARTED_AS.lock().unwrap_or_else(|e| e.into_inner()) = Some(first.clone());
    match first {
        // A default user held on classic by the cached kill switch: refresh it in the
        // background, so flipping the release's `defaultClient` back reaches them.
        Effective::Classic if under_kill_switch(&read_choice(&data_dir), &shell) => {
            FETCH.store(FETCH_PENDING, Ordering::SeqCst);
            return Startup::OpenReact;
        }
        Effective::Classic => return Startup::OpenReact,
        _ if classic_requested() => {
            log_line(
                &data_dir,
                "classic app requested on start; the choice stays",
            );
            *STARTED_AS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Effective::Classic);
            return Startup::OpenReact;
        }
        // No thread before Tauri's startup is done with the environment: the fetch starts when
        // the classic window first asks for the notice or the status.
        Effective::ClassicFetchingRune(_) | Effective::ClassicAfterFailure => {
            log_line(&data_dir, &format!("opening the classic app: {first:?}"));
            FETCH.store(FETCH_PENDING, Ordering::SeqCst);
            return Startup::OpenReact;
        }
        Effective::Rune(_) => {}
    }
    let update = {
        let data_dir = data_dir.clone();
        let shell = shell.clone();
        std::thread::spawn(move || update_in_background(&data_dir, &shell))
    };
    let mut spawner = OsSpawner {
        classic_exe: std::env::current_exe().ok(),
    };
    match hand_off(&data_dir, &shell, &mut spawner, FAST_EXIT) {
        Outcome::HandedOff { version } => {
            log::info!("[rune-handoff] Rune {version} took the start");
            let deadline = Instant::now() + UPDATE_GRACE;
            while !update.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(200));
            }
            Startup::Exit
        }
        Outcome::OpenReact {
            effective,
            fallback,
        } => {
            *STARTED_AS.lock().unwrap_or_else(|e| e.into_inner()) = Some(effective);
            *FALLBACK.lock().unwrap_or_else(|e| e.into_inner()) = fallback;
            // Rune did not take the start; a new version may follow the failure.
            FETCH.store(FETCH_PENDING, Ordering::SeqCst);
            Startup::OpenReact
        }
    }
}

/// The background fetch of this app's Rune version: none, pending (waiting for the classic
/// window), running, done (installed or nothing to do), failed.
static FETCH: AtomicU8 = AtomicU8::new(FETCH_NONE);
const FETCH_NONE: u8 = 0;
const FETCH_PENDING: u8 = 1;
const FETCH_RUNNING: u8 = 2;
const FETCH_DONE: u8 = 3;
const FETCH_FAILED: u8 = 4;

/// How this start resolved, for the status.
static STARTED_AS: Mutex<Option<Effective>> = Mutex::new(None);

/// Starts the pending background fetch once, on its own thread.
fn start_pending_fetch() {
    if FETCH
        .compare_exchange(
            FETCH_PENDING,
            FETCH_RUNNING,
            Ordering::SeqCst,
            Ordering::SeqCst,
        )
        .is_err()
    {
        return;
    }
    let Ok(data_dir) = data_dir() else {
        FETCH.store(FETCH_FAILED, Ordering::SeqCst);
        return;
    };
    std::thread::spawn(move || {
        let ok = update_in_background(&data_dir, &Shell::current());
        FETCH.store(if ok { FETCH_DONE } else { FETCH_FAILED }, Ordering::SeqCst);
    });
}

fn fetch_state() -> &'static str {
    match FETCH.load(Ordering::SeqCst) {
        FETCH_PENDING => "pending",
        FETCH_RUNNING => "running",
        FETCH_DONE => "done",
        FETCH_FAILED => "failed",
        _ => "none",
    }
}

/// Whether a device with no explicit choice opens classic only because of the cached
/// `remoteDefault` kill switch.
fn under_kill_switch(choice: &UiChoice, shell: &Shell) -> bool {
    choice.client.is_none()
        && choice.remote_default == Some(Client::React)
        && shell.default == Client::Rune
        && shell.supported
}

/// Fetches the channel's Rune manifest for this app's version, caches its kill switch and
/// fetches the archive [`wants_archive`] picks, for the next start to run. The download shows
/// no progress: that belongs to the foreground "Use Rune" install. False on a failure.
fn update_in_background(data_dir: &Path, shell: &Shell) -> bool {
    let source = install::Source::for_shell(shell, handoff_channel(shell));
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(_) => return false,
    };
    let result = runtime.block_on(background_fetch(data_dir, shell, &source));
    match result {
        Ok(Some(version)) => {
            log_line(
                data_dir,
                &format!("update: Rune {version} installed for the next start"),
            );
            true
        }
        Ok(None) => {
            log_line(data_dir, "update: no Rune to fetch for this version");
            true
        }
        Err(e) => {
            log_line(data_dir, &format!("update failed: {e:#}"));
            false
        }
    }
}

/// [`update_in_background`]'s work: `Some(version)` when an archive was installed.
async fn background_fetch(
    data_dir: &Path,
    shell: &Shell,
    source: &install::Source,
) -> anyhow::Result<Option<String>> {
    let root = rune_root(data_dir);
    let platform = install::platform_key().ok_or_else(|| anyhow::anyhow!("no platform"))?;
    let manifest = install::fetch_manifest(source).await?;
    // The kill switch belongs to the release this app runs: a stable manifest of another
    // version (never fetched by the release source) does not set it.
    if install::runs_on(shell, &manifest.version) {
        if let Err(e) = cache_remote_default(data_dir, manifest.default_client.as_deref()) {
            log_line(
                data_dir,
                &format!("update: cannot cache the default client: {}", e.kind()),
            );
        }
    }
    let choice = read_choice(data_dir);
    let wanted = choice.client.or(choice.remote_default);
    if wanted.unwrap_or(shell.default) != Client::Rune {
        return Ok(None);
    }
    let installs = install::installs(&root);
    if !wants_archive(shell, &installs, &manifest.version) {
        return Ok(None);
    }
    let asset = manifest.asset(platform)?.clone();
    let key = install::public_key()?;
    let bytes = install::fetch_archive(source, &asset, false).await?;
    install::install(&root, &manifest.version, &asset, &bytes, &key)?;
    Ok(Some(manifest.version))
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
    install::platform_key().is_some() && (cfg!(feature = "rune-web") || choice::local_handoff())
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
    /// The client this computer is set to: the explicit choice, else the default.
    pub client: Client,
    /// Whether `client` is the user's own choice.
    pub explicit: bool,
    pub installed_version: Option<String>,
    /// How a start would go now (a finished fetch turns `classicFetchingRune` into `rune`).
    pub effective: Effective,
    /// How this start went.
    pub started_as: Option<Effective>,
    /// The background fetch: `none`, `pending`, `running`, `done` or `failed`.
    pub fetch: &'static str,
}

#[tauri::command]
pub fn rune_handoff_status() -> Result<HandoffStatus, String> {
    start_pending_fetch();
    let data_dir = data_dir()?;
    let choice = read_choice(&data_dir);
    let shell = Shell::current();
    let installs = install::installs(&rune_root(&data_dir));
    Ok(HandoffStatus {
        available: available(),
        client: choice
            .client
            .or(choice.remote_default)
            .unwrap_or(shell.default),
        explicit: choice.client.is_some(),
        effective: effective(&choice, &shell, &installs),
        installed_version: installs.into_iter().next().map(|i| i.version),
        started_as: STARTED_AS.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        fetch: fetch_state(),
    })
}

#[derive(Serialize)]
pub struct HandoffNotice {
    pub title: &'static str,
    pub description: &'static str,
}

/// The fallback toast's text, once. The classic window asks at mount, so this also starts a
/// pending background fetch.
#[tauri::command]
pub fn rune_handoff_take_notice() -> Option<HandoffNotice> {
    start_pending_fetch();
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

/// Downloads, verifies and unpacks the Rune archive for this app: on stable its own version,
/// on nightly the newest. Returns its version.
#[tauri::command]
pub async fn rune_handoff_install() -> Result<String, String> {
    if !available() {
        return Err("Rune is not offered on this build".into());
    }
    let data_dir = data_dir()?;
    let shell = Shell::current();
    let source = install::Source::for_shell(&shell, handoff_channel(&shell));
    let (version, installed) = install::fetch_and_install(&rune_root(&data_dir), &source, &shell)
        .await
        .map_err(|e| {
            log::warn!("[rune-handoff] install failed: {e:#}");
            format!("{e:#}")
        })?;
    log::info!("[rune-handoff] Rune {version} {installed:?}");
    Ok(version)
}

/// Quits through the normal exit cleanup and starts again, which hands off to Rune.
fn quit_and_relaunch(app: &tauri::AppHandle, why: &str) -> Result<(), String> {
    if crate::exit_cleanup_in_progress() {
        return Err("Troupe is already quitting".into());
    }
    RELAUNCH.store(true, Ordering::SeqCst);
    log::info!("[rune-handoff] {why}");
    app.exit(0);
    Ok(())
}

/// "Use Rune on this computer": writes `client: rune` and clears every failure mark, so a
/// failed install is tried again, when the next start would then run Rune. Returns that
/// version. Nothing changes otherwise, so "Use Rune" never restarts into the classic app.
pub fn switch_to_rune(data_dir: &Path, shell: &Shell) -> Result<String, String> {
    let mut choice = read_choice(data_dir);
    let set_rune = |c: &mut UiChoice| {
        c.client = Some(Client::Rune);
        c.failed_starts = 0;
    };
    set_rune(&mut choice);
    let root = rune_root(data_dir);
    let retried: Vec<Install> = install::installs(&root)
        .into_iter()
        .map(|i| Install { failed: false, ..i })
        .collect();
    let Effective::Rune(version) = effective(&choice, shell, &retried) else {
        return Err("Rune is not installed yet".into());
    };
    update_choice(data_dir, set_rune).map_err(|e| format!("cannot save the choice: {e}"))?;
    install::clear_failed(&root);
    Ok(version)
}

/// Sets `client: rune`, then quits and starts again, which hands off to Rune.
#[tauri::command]
pub fn rune_handoff_switch(app: tauri::AppHandle) -> Result<(), String> {
    let version = switch_to_rune(&data_dir()?, &Shell::current())?;
    quit_and_relaunch(&app, &format!("switching to Rune {version}"))
}

/// "Restart into Rune" once a first-start fetch finished: quits and starts again without
/// writing `client`, so a default user stays a default user (and the kill switch reaches them).
#[tauri::command]
pub fn rune_handoff_restart(app: tauri::AppHandle) -> Result<(), String> {
    let data_dir = data_dir()?;
    let installs = install::installs(&rune_root(&data_dir));
    match effective(&read_choice(&data_dir), &Shell::current(), &installs) {
        Effective::Rune(_) => quit_and_relaunch(&app, "restarting into Rune"),
        _ => Err("Rune is not ready yet".into()),
    }
}
