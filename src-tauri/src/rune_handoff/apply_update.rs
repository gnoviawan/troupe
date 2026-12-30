//! A start with `TROUPE_APPLY_UPDATE=1` applies a shell update and starts again: Rune's
//! updater in Classic mode quits and starts this exe that way once it downloaded the Rune
//! archive of the next version V' (plan S080 section 2).
//!
//! No window opens: Tauri builds with no window, so the classic UI never loads. The shell runs
//! the Tauri updater from Rust on the stored channel (`updater.updateChannel` in
//! `updater-preferences.json`, stable by default), the same endpoints, version rule and
//! signature check as the classic updater. Before the install it takes the classic updater's
//! pre-update backup of the data dir. Then it starts this exe again, plain: at V' after an
//! install (the handoff finds `rune/V'` and opens it), at the old version V on any failure or
//! when no update is offered (`rune/V` still matches). Every path ends in a relaunch, so the
//! user is never left with no window.
//!
//! On Windows the installer ends this process itself and starts the new version.

use std::ffi::OsStr;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::install::Channel;
use super::{log_line, update_channel};

/// Set by Rune's "Install and restart" on the classic exe it starts.
pub const APPLY_UPDATE_ENV: &str = "TROUPE_APPLY_UPDATE";

/// The updater's request timeout, check and download alike (the classic download's 30 min).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How long the start waits for a quitting Rune's server to let go of the data dir.
const WAIT_UNLOCK: Duration = Duration::from_secs(15);

/// The classic backups' folder in the data dir, and how many the backup keeps.
pub const BACKUPS_DIR: &str = "backups";
const MAX_BACKUPS: usize = 3;
const BACKUP_INFO_FILE: &str = "backup-info.json";
/// Top-level data-dir entries the backup leaves out, as the classic backup does
/// (`tauri-backup-api.ts`), plus the Rune installs, which the handoff downloads again.
const EXCLUDED_TOP_LEVEL: &[&str] = &[
    BACKUPS_DIR,
    "versions",
    "acp-registry-binaries",
    "acp-catalog",
    "mcp-catalog",
    "browser-agent-profile",
    "browser-sessions",
    "browser-artifacts",
    super::RUNE_DIR,
];
/// Data-lock sidecars: held locked while a host runs, and carry no data.
const LOCK_SIDECARS: &[&str] = &[".termul.lock", "store.json.lock", "projects.json.lock"];

/// Whether an env value asks for an update start: exactly `1`.
pub fn is_request(value: Option<&OsStr>) -> bool {
    value.is_some_and(|v| v == "1")
}

/// Whether this start applies an update. Clears the variable, so neither the relaunch nor any
/// child (the Windows installer) inherits it. Runs before any thread exists.
pub fn take_request() -> bool {
    let requested = is_request(std::env::var_os(APPLY_UPDATE_ENV).as_deref());
    std::env::remove_var(APPLY_UPDATE_ENV);
    requested
}

/// The steps of a shell update, behind a trait so the decisions are tested with a fake.
pub trait ShellUpdate {
    /// The newer version offered on `channel`, or `None` when this app is up to date.
    fn check(&mut self, channel: Channel) -> Result<Option<String>, String>;
    /// The pre-update backup of the data dir.
    fn back_up(&mut self) -> Result<(), String>;
    /// Downloads, verifies and installs the version `check` found.
    fn install(&mut self) -> Result<(), String>;
}

/// The step a failed update stopped at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Check,
    Backup,
    Install,
}

/// How an update start went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applied {
    Installed { from: String, to: String },
    UpToDate { version: String },
    Failed { version: String, step: Step },
}

/// The version the relaunch runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relaunch {
    /// The installed update.
    New(String),
    /// The old version, after a failure.
    Old(String),
    /// This version: no update was offered.
    Same(String),
}

impl Applied {
    /// One log line.
    pub fn describe(&self) -> String {
        match self {
            Applied::Installed { from, to } => format!("installed {to} over {from}"),
            Applied::UpToDate { version } => format!("{version} is up to date"),
            Applied::Failed { version, step } => format!("{step:?} failed; staying at {version}"),
        }
    }
}

impl Relaunch {
    /// One log line.
    pub fn describe(&self) -> String {
        match self {
            Relaunch::New(v) => format!("relaunching at the new version {v}"),
            Relaunch::Old(v) => format!("relaunching at the old version {v}"),
            Relaunch::Same(v) => format!("relaunching at {v}"),
        }
    }
}

/// Checks the stored channel and, when a newer version is offered, backs up the data dir and
/// installs it. A failed backup installs nothing. `data_dir` holds the channel setting; with
/// none the channel is stable.
pub fn apply_update(
    data_dir: Option<&Path>,
    current: &str,
    update: &mut dyn ShellUpdate,
) -> Applied {
    let channel = data_dir.map(update_channel).unwrap_or(Channel::Stable);
    let failed = |step, reason: String| {
        if let Some(dir) = data_dir {
            log_line(
                dir,
                &format!("apply update: {step:?} failed: {}", redact(&reason)),
            );
        }
        Applied::Failed {
            version: current.to_owned(),
            step,
        }
    };
    let to = match update.check(channel) {
        Ok(Some(to)) => to,
        Ok(None) => {
            return Applied::UpToDate {
                version: current.to_owned(),
            }
        }
        Err(e) => return failed(Step::Check, e),
    };
    if let Some(dir) = data_dir {
        log_line(
            dir,
            &format!("apply update: {current} -> {to} on {channel:?}"),
        );
    }
    if let Err(e) = update.back_up() {
        return failed(Step::Backup, e);
    }
    match update.install() {
        Ok(()) => Applied::Installed {
            from: current.to_owned(),
            to,
        },
        Err(e) => failed(Step::Install, e),
    }
}

/// The relaunch after `applied`: the new version after an install, else the one that runs.
pub fn relaunch_for(applied: &Applied) -> Relaunch {
    match applied {
        Applied::Installed { to, .. } => Relaunch::New(to.clone()),
        Applied::UpToDate { version } => Relaunch::Same(version.clone()),
        Applied::Failed { version, .. } => Relaunch::Old(version.clone()),
    }
}

/// [`apply_update`] that survives a panic in a step: a panic is a failure at the old version.
pub fn apply_update_guarded(
    data_dir: Option<&Path>,
    current: &str,
    update: &mut dyn ShellUpdate,
) -> Applied {
    catch_unwind(AssertUnwindSafe(|| apply_update(data_dir, current, update))).unwrap_or_else(
        |_| {
            if let Some(dir) = data_dir {
                log_line(dir, "apply update: a step panicked");
            }
            Applied::Failed {
                version: current.to_owned(),
                step: Step::Install,
            }
        },
    )
}

/// Replaces every `http://` or `https://` word in an error with `<url>`: errors reach the log.
pub fn redact(message: &str) -> String {
    message
        .split(' ')
        .map(|word| {
            match ["http://", "https://"]
                .iter()
                .find_map(|scheme| word.find(scheme))
            {
                Some(at) => format!("{}<url>", &word[..at]),
                None => word.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `backup-info.json`, as the classic backup writes it.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub id: String,
    pub timestamp: String,
    pub version: String,
    pub size: u64,
    pub file_count: u64,
}

/// The classic updater's pre-update backup: copies the data dir into
/// `backups/<id>/` (leaving out [`EXCLUDED_TOP_LEVEL`], lock sidecars and symlinks), writes
/// `backup-info.json`, then keeps the newest [`MAX_BACKUPS`]. A failed copy removes its folder.
/// `id` is the backup's name (the classic one uses the time in milliseconds).
pub fn back_up(
    data_dir: &Path,
    id: &str,
    version: &str,
    timestamp: &str,
) -> std::io::Result<PathBuf> {
    let backups = data_dir.join(BACKUPS_DIR);
    fs::create_dir_all(&backups)?;
    let target = backups.join(id);
    // Not recursive: an existing folder (or link) of that name fails here and is left alone.
    fs::create_dir(&target)?;
    if let Err(e) = fill_backup(data_dir, &target, id, version, timestamp) {
        let _ = fs::remove_dir_all(&target);
        return Err(e);
    }
    prune_backups(&backups, MAX_BACKUPS);
    Ok(target)
}

/// [`back_up`]'s copy into `target` and its `backup-info.json`.
fn fill_backup(
    data_dir: &Path,
    target: &Path,
    id: &str,
    version: &str,
    timestamp: &str,
) -> std::io::Result<()> {
    let mut totals = (0u64, 0u64);
    for entry in fs::read_dir(data_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if EXCLUDED_TOP_LEVEL.iter().any(|x| name == OsStr::new(x)) {
            continue;
        }
        copy_entry(&entry.path(), &target.join(&name), &mut totals)?;
    }
    let info = BackupInfo {
        id: id.to_owned(),
        timestamp: timestamp.to_owned(),
        version: version.to_owned(),
        size: totals.0,
        file_count: totals.1,
    };
    let json = serde_json::to_vec_pretty(&info).map_err(std::io::Error::other)?;
    fs::write(target.join(BACKUP_INFO_FILE), json)
}

/// Copies a file or folder, skipping symlinks, other non-regular entries and lock sidecars.
/// Adds the bytes and files copied to `totals`.
fn copy_entry(src: &Path, dest: &Path, totals: &mut (u64, u64)) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_entry(&entry.path(), &dest.join(entry.file_name()), totals)?;
        }
        return Ok(());
    }
    if !meta.is_file() {
        return Ok(());
    }
    let sidecar = src
        .file_name()
        .is_some_and(|n| LOCK_SIDECARS.iter().any(|x| n == OsStr::new(x)));
    if sidecar {
        return Ok(());
    }
    totals.0 += fs::copy(src, dest)?;
    totals.1 += 1;
    Ok(())
}

/// Removes all but the newest `keep` backups (by their info's timestamp); folders without a
/// readable `backup-info.json` are not the backup's and stay.
fn prune_backups(backups: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(backups) else {
        return;
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let info: BackupInfo =
                serde_json::from_slice(&fs::read(e.path().join(BACKUP_INFO_FILE)).ok()?).ok()?;
            Some((info.timestamp, e.path()))
        })
        .collect();
    // ISO 8601 UTC timestamps sort by time as text.
    found.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in found.into_iter().skip(keep) {
        let _ = fs::remove_dir_all(path);
    }
}

/// The real steps: the Tauri updater plugin of `app` and the backup of `data_dir`.
struct TauriUpdate {
    app: tauri::AppHandle,
    data_dir: Option<PathBuf>,
    pending: Option<tauri_plugin_updater::Update>,
}

impl ShellUpdate for TauriUpdate {
    fn check(&mut self, channel: Channel) -> Result<Option<String>, String> {
        use crate::server_update::UpdateChannel;
        use crate::updater_api::{accepts_channel_update, signed_channel_endpoint};
        use tauri_plugin_updater::UpdaterExt;

        let mut builder = self.app.updater_builder().timeout(REQUEST_TIMEOUT);
        // Stable keeps the configured endpoints and version rule, as the classic `check()`;
        // nightly reads its own manifest with the classic channel rule.
        if channel == Channel::Nightly {
            let parsed = UpdateChannel::Nightly;
            let url = signed_channel_endpoint(parsed).ok_or("no nightly endpoint")?;
            let endpoint = url::Url::parse(url).map_err(|e| e.to_string())?;
            builder = builder
                .endpoints(vec![endpoint])
                .map_err(|e| e.to_string())?
                .version_comparator(move |current, remote| {
                    accepts_channel_update(parsed, &current, &remote.version)
                });
        }
        let updater = builder.build().map_err(|e| e.to_string())?;
        let update = tauri::async_runtime::block_on(updater.check()).map_err(|e| e.to_string())?;
        let version = update.as_ref().map(|u| u.version.clone());
        self.pending = update;
        Ok(version)
    }

    fn back_up(&mut self) -> Result<(), String> {
        let dir = self
            .data_dir
            .as_deref()
            .ok_or("the data folder is unknown")?;
        let now = chrono::Utc::now();
        back_up(
            dir,
            &now.timestamp_millis().to_string(),
            env!("CARGO_PKG_VERSION"),
            &now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        )
        .map(|_| ())
        .map_err(|e| format!("backup: {}", e.kind()))
    }

    fn install(&mut self) -> Result<(), String> {
        let update = self.pending.take().ok_or("no update was found")?;
        // Verifies the signature against the configured key before installing.
        tauri::async_runtime::block_on(update.download_and_install(|_, _| {}, || {}))
            .map_err(|e| e.to_string())
    }
}

/// Starts this exe again with no arguments and ends this process. Tauri's restart finds the
/// AppImage (not its mounted exe) and a macOS bundle whose binary was renamed.
fn relaunch(app: &tauri::AppHandle, how: &Relaunch, data_dir: Option<&Path>) -> ! {
    use tauri::Manager;
    if let Some(dir) = data_dir {
        log_line(dir, &format!("apply update: {}", how.describe()));
    }
    let mut env = app.env();
    env.args_os.truncate(1);
    tauri::process::restart(&env)
}

/// The update start: Tauri with no window, the update on its own thread, then the relaunch.
/// A Tauri that cannot build still starts this exe again.
pub fn run(mut context: tauri::Context<tauri::Wry>, data_dir: Option<PathBuf>) {
    // The classic window is never created, so the classic UI does not load.
    context.config_mut().app.windows.clear();
    let current = env!("CARGO_PKG_VERSION").to_owned();
    let setup_dir = data_dir.clone();
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let app = app.handle().clone();
            std::thread::spawn(move || {
                if let Some(dir) = &setup_dir {
                    // A quitting Rune's server may still hold the data dir the backup copies.
                    super::wait_for_unlock(dir, WAIT_UNLOCK);
                }
                let mut update = TauriUpdate {
                    app: app.clone(),
                    data_dir: setup_dir.clone(),
                    pending: None,
                };
                let applied = apply_update_guarded(setup_dir.as_deref(), &current, &mut update);
                if let Some(dir) = &setup_dir {
                    log_line(dir, &format!("apply update: {}", applied.describe()));
                }
                relaunch(&app, &relaunch_for(&applied), setup_dir.as_deref());
            });
            Ok(())
        })
        .build(context);
    match built {
        Ok(app) => app.run(|_, _| {}),
        Err(e) => {
            if let Some(dir) = &data_dir {
                log_line(
                    dir,
                    &format!(
                        "apply update: Tauri did not build: {}",
                        redact(&e.to_string())
                    ),
                );
            }
            relaunch_plain();
        }
    }
}

/// The relaunch when no Tauri app exists: this exe (the AppImage on Linux), plain.
fn relaunch_plain() {
    let exe = std::env::var_os("APPIMAGE")
        .filter(|_| cfg!(target_os = "linux"))
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok());
    if let Some(exe) = exe {
        let _ = std::process::Command::new(exe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}
