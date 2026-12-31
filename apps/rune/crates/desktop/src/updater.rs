//! Rune's own updater (Settings, About and Help > Check for Updates). An archive newer than
//! this build is downloaded, checked against its manifest's size and sha256 and the updater
//! key's minisign signature (`troupe-update`), and only then unpacked. Nothing is installed
//! from an archive that fails a check.
//!
//! Opened by the classic app (`TROUPE_CLASSIC_EXE`, Classic mode), Rune follows the shell, as
//! Rune's version must equal the shell's. The channel is the shell's (`updater.updateChannel`
//! in `updater-preferences.json`), and the check reads the shell's own feed (`latest.json` on
//! Stable, `nightly.json` on Nightly) for the version V' the shell installs. Download fetches
//! the Rune archive of V' (`rune_manifest_url`) into `<data dir>/rune/<V'>/`, and Install and
//! restart quits and starts the classic exe with `TROUPE_APPLY_UPDATE=1`: the shell installs
//! V' and starts again, and its handoff opens `rune/<V'>`. A classic app a package manager
//! installed (the AUR) is told the version and offered no download.
//!
//! Standalone, the check reads the channel's `rune-nightly.json` or `rune-stable.json`, the
//! update unpacks into a staging folder beside the exe, and Install and restart swaps each file
//! in with a `.old` kept (renaming the running exe first, which Windows allows), then starts
//! the new exe once this one has quit.
//!
//! Logs and the card's error lines never carry URLs or paths (`redact`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use model::updater::{Channel, Phase, Step};
use rune::{AppHandle, Tx};
use troupe_app::{ShellHooks, State, UpdaterHooks};
use troupe_update::{Asset, Installed, Swapped};

use crate::switch_back::{Classic, Pending};

#[path = "updater_shell.rs"]
mod shell;
pub use shell::*;
#[path = "updater_release.rs"]
mod release;
#[path = "updater_reminder.rs"]
pub mod reminder;

/// The updater key (`plugins.updater.pubkey` in `src-tauri/tauri.conf.json`); a test keeps the
/// two equal.
pub const UPDATER_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDZFNDdGQUQ5NTc4M0Q5OTIKUldTUzJZTlgyZnBIYmdObmg3dFc0QS9PN3F5N2Y5dUNoTy94dWcvTmNxam10Y25tS240dm0ySnYK";
/// Set on the exe an update starts: wait for the quitting one to let go of its instance.
pub const UPDATE_WAIT_ENV: &str = "TROUPE_RUNE_UPDATE_WAIT";
/// Set on the classic exe Install and restart starts in Classic mode: the shell installs its
/// update, then starts again (`src-tauri/src/rune_handoff/apply_update.rs`).
pub const APPLY_UPDATE_ENV: &str = "TROUPE_APPLY_UPDATE";
pub const RUNE_MANIFEST_ENV: &str = "TROUPE_RUNE_MANIFEST_URL";
/// The first check's delay after the window opens.
const START_CHECK_DELAY: Duration = Duration::from_secs(8);
/// The classic app's `BASE_CHECK_INTERVAL_MS`: 12 hours, plus up to 2 hours (`CHECK_STAGGER_MS`).
const BASE_CHECK: Duration = Duration::from_secs(12 * 60 * 60);
const CHECK_STAGGER: Duration = Duration::from_secs(2 * 60 * 60);
/// A standalone download's folder beside the exe is `.update-<version>`.
const STAGING_PREFIX: &str = ".update-";
/// Written into a staging folder when the updater makes it; cleanup removes only folders that
/// hold it, so a user's own `.update-…` folder is never touched.
const STAGING_MARKER: &str = ".troupe-rune-update";

/// Where an install goes: beside the classic app's installs, or beside this exe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Classic { root: PathBuf, classic: Classic },
    Standalone { exe: PathBuf },
}

/// Where the manifest comes from: the channel's URL, or `TROUPE_RUNE_MANIFEST_URL` (a URL, or
/// a local `rune-nightly.json` with its archives beside it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Release(String),
    Url(String),
    File(PathBuf),
}

impl Source {
    /// Rune's manifest at `channel_url`, unless `TROUPE_RUNE_MANIFEST_URL` names another.
    pub fn pick(channel_url: &str, env: impl Fn(&str) -> Option<String>) -> Source {
        Source::pick_with(RUNE_MANIFEST_ENV, channel_url, env)
    }

    /// The manifest at `channel_url`, unless the variable `var` names another.
    pub fn pick_with(var: &str, channel_url: &str, env: impl Fn(&str) -> Option<String>) -> Source {
        match env(var).map(|v| v.trim().to_owned()) {
            Some(v) if v.starts_with("https://") || v.starts_with("http://") => Source::Url(v),
            Some(v) if !v.is_empty() => Source::File(PathBuf::from(v.strip_prefix("file://").unwrap_or(&v))),
            _ => Source::Release(channel_url.to_owned()),
        }
    }
}

/// What a finished download left to switch to. `remove` is true only when this download
/// unpacked the version. A version that was already installed stays on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ready {
    Classic { root: PathBuf, version: String, remove: bool },
    Standalone { staging: PathBuf },
}

/// What starts once the app has quit: the classic app, which applies its own update first,
/// or the swapped standalone exe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relaunch {
    Classic(Pending),
    Rune(PathBuf),
}

/// What a check found. `asset` is `None` in Classic mode until the download reads the Rune
/// manifest of `version` from `source`.
struct Found {
    version: String,
    asset: Option<Asset>,
    source: Source,
}

/// A check's answer when there is a newer version.
enum Newer {
    /// Troupe downloads and installs it.
    InApp(Found),
    /// It has no update feed, so the user gets it from its release page.
    Manual { version: String, page: String },
}

/// Bumped when the channel changes, so a check or download already running cannot install
/// the build it found on the previous channel.
static EPOCH: AtomicU64 = AtomicU64::new(0);
static PERIODIC: AtomicBool = AtomicBool::new(false);

static MODE: OnceLock<Mode> = OnceLock::new();
static HANDLE: Mutex<Option<AppHandle<State>>> = Mutex::new(None);
static FOUND: Mutex<Option<Found>> = Mutex::new(None);
static READY: Mutex<Option<Ready>> = Mutex::new(None);
static PENDING: Mutex<Option<Relaunch>> = Mutex::new(None);

/// Puts `found` back so a retry can download it. A channel change, or a newer check that
/// already stored its own build, keeps what is there.
fn restore_found(started: u64, found: Found) {
    let mut slot = lock(&FOUND);
    if still_current(started) && slot.is_none() {
        *slot = Some(found);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Drops every word that names a URL or a path, so a log line or the card names no host and
/// no user folder.
pub fn redact(message: &str) -> String {
    message
        .split(' ')
        .map(|w| if w.contains("://") || w.contains('/') || w.contains('\\') { "…" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

/// This build's version: `VERSION` beside the exe (the packer writes it), else the crate's.
pub fn current_version() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::read_to_string(exe.with_file_name("VERSION")).ok())
        .map(|v| v.trim().to_owned())
        .filter(|v| troupe_update::is_version(v))
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned())
}

/// The mode for this start: classic when the classic app opened it.
pub fn mode_for(data_dir: &Path, classic: Option<Classic>, exe: Option<PathBuf>) -> Option<Mode> {
    match classic {
        Some(classic) => Some(Mode::Classic { root: data_dir.join("rune"), classic }),
        None => exe.map(|exe| Mode::Standalone { exe }),
    }
}

/// Offers the updater; call before the app runs. Off where no archive is published.
pub fn install(data_dir: &Path, classic: Option<Classic>) {
    if troupe_update::platform_key().is_none() {
        log::info!("[updater] no Rune build for this computer; no updater");
        return;
    }
    let Some(mode) = mode_for(data_dir, classic, std::env::current_exe().ok()) else { return };
    let shell = match &mode {
        Mode::Standalone { exe } => {
            remove_leftovers(exe);
            None
        }
        Mode::Classic { classic, .. } => {
            shell::follow(data_dir);
            let managed = cfg!(target_os = "linux") && package_managed(classic, Path::new(shell::PACMAN_DB));
            log::info!("[updater] following the classic app's updater{}", if managed { "; a package manager updates it" } else { "" });
            Some(ShellHooks { channel: shell::shell_channel, set_channel: shell::set_shell_channel, managed })
        }
    };
    let _ = MODE.set(mode);
    reminder::follow(data_dir);
    troupe_app::set_updater(UpdaterHooks {
        version: current_version,
        check,
        download,
        install: install_now,
        abandon,
        reminder: reminder::read,
        set_reminder: reminder::write,
        shell,
    });
}

/// How long to wait before the next automatic check. `jitter_ms` is any value; the wait is
/// 12 hours plus `jitter_ms` modulo 2 hours, the classic app's 12 to 14 hour range.
pub fn periodic_delay(jitter_ms: u64) -> Duration {
    let span = CHECK_STAGGER.as_millis() as u64;
    BASE_CHECK + Duration::from_millis(jitter_ms % span.max(1))
}

fn epoch() -> u64 {
    EPOCH.load(Ordering::Relaxed)
}

fn still_current(started: u64) -> bool {
    started == epoch()
}

/// Forgets a download from the channel the user left, and removes the folder it unpacked.
/// The classic handoff starts the newest install, so a folder left behind would run anyway.
pub fn abandon() {
    EPOCH.fetch_add(1, Ordering::Relaxed);
    let found = lock(&FOUND).take();
    let ready = lock(&READY).take();
    if let Some(ready) = ready.as_ref() {
        remove_placed(ready);
    }
    if found.is_some() || ready.is_some() {
        log::info!("[updater] dropped a download from the previous channel");
    }
}

/// Keeps `ready` only while `started` is still the current channel. A channel change removes
/// the folder this download unpacked.
fn keep_ready(started: u64, ready: Ready) -> bool {
    if !still_current(started) {
        remove_placed(&ready);
        return false;
    }
    *lock(&READY) = Some(ready.clone());
    if still_current(started) {
        return true;
    }
    if lock(&READY).as_ref() == Some(&ready) {
        lock(&READY).take();
    }
    remove_placed(&ready);
    false
}

fn jitter_ms() -> u64 {
    let mut buf = [0u8; 8];
    let _ = getrandom::fill(&mut buf);
    u64::from_le_bytes(buf)
}

/// Checks again on the classic interval. Channel `none` and the automatic-check switch skip
/// the check inside `updater_auto_check`.
fn schedule_periodic() {
    if PERIODIC.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        loop {
            let wait = periodic_delay(jitter_ms());
            log::info!("[updater] next automatic check in {}s", wait.as_secs());
            std::thread::sleep(wait);
            post(|s| s.updater_auto_check());
        }
    });
}

/// Hands the updater the app, and checks once the window has settled.
pub fn attach(handle: AppHandle<State>) {
    if MODE.get().is_none() {
        return;
    }
    *lock(&HANDLE) = Some(handle);
    std::thread::spawn(|| {
        std::thread::sleep(START_CHECK_DELAY);
        post(|s| s.updater_auto_check());
    });
    schedule_periodic();
}

fn post(f: impl FnOnce(&mut State) + Send + 'static) {
    if let Some(handle) = lock(&HANDLE).clone() {
        handle.update(move |s, _| f(s));
    }
}

fn report(phase: Phase) {
    post(move |s| s.updater_report(phase));
}

fn fail(step: Step, e: &anyhow::Error) {
    let message = redact(&format!("{e:#}"));
    log::warn!("[updater] {step:?} failed: {message}");
    report(Phase::Failed { step, message });
}

fn public_key() -> anyhow::Result<minisign_verify::PublicKey> {
    #[cfg(debug_assertions)]
    if let Some(key) = std::env::var("TROUPE_RUNE_PUBKEY").ok().filter(|k| !k.trim().is_empty()) {
        return troupe_update::resolve_public_key(&key);
    }
    troupe_update::resolve_public_key(UPDATER_PUBKEY)
}

fn read_manifest(source: &Source) -> anyhow::Result<troupe_update::Manifest> {
    use anyhow::Context as _;
    match source {
        Source::Release(url) | Source::Url(url) => troupe_update::fetch::fetch_manifest(url),
        Source::File(path) => serde_json::from_slice(&std::fs::read(path).context("cannot read the local rune-nightly.json")?)
            .context("rune-nightly.json is not a manifest"),
    }
}

/// The archive for an install: a local file beside a local manifest, or a finished download
/// that removes itself when dropped.
enum Archive {
    Downloaded(troupe_update::fetch::Download),
    Local(PathBuf),
}

impl Archive {
    fn path(&self) -> &Path {
        match self {
            Archive::Downloaded(download) => download.path(),
            Archive::Local(path) => path,
        }
    }
}

/// Fetches the archive into `dir` (or finds it beside a local manifest), streaming a download
/// to a temp file there. Nothing is held in memory, and a failed download leaves no file.
fn read_archive(
    source: &Source,
    asset: &Asset,
    dir: &Path,
    progress: impl FnMut(u64, u64),
) -> anyhow::Result<Archive> {
    match source {
        Source::Release(_) => Ok(Archive::Downloaded(troupe_update::fetch::download_archive(
            asset,
            dir,
            troupe_update::fetch::DEFAULT_TIMEOUTS,
            progress,
        )?)),
        // The override names the manifest; the archive comes from the asset's own URL.
        Source::Url(_) => Ok(Archive::Downloaded(troupe_update::fetch::download(
            &asset.url,
            asset.size,
            troupe_update::MAX_ARCHIVE_BYTES,
            dir,
            troupe_update::fetch::DEFAULT_TIMEOUTS,
            progress,
        )?)),
        Source::File(path) => Ok(Archive::Local(
            path.parent().unwrap_or(Path::new(".")).join(&asset.file),
        )),
    }
}

/// The check's answer for a manifest: Available when it is newer than `current`.
pub fn compare(manifest: &troupe_update::Manifest, platform: &str, current: &str) -> anyhow::Result<Option<Asset>> {
    let asset = manifest.asset(platform)?;
    Ok(troupe_update::is_newer(&manifest.version, current).then(|| asset.clone()))
}

/// What a check on `channel` finds in `mode`: the newer version, its archive when known, and
/// where its Rune manifest is.
fn find(mode: &Mode, channel: Channel) -> anyhow::Result<Option<Newer>> {
    let env = |name: &str| std::env::var(name).ok();
    let platform = troupe_update::platform_key().ok_or_else(|| anyhow::anyhow!("no Rune build for this computer"))?;
    let current = current_version();
    match mode {
        Mode::Classic { .. } => {
            let feed = channel.shell_manifest().ok_or_else(|| anyhow::anyhow!("update checks are off"))?;
            let source = Source::pick_with(SHELL_MANIFEST_ENV, feed, env);
            // The shell installs its feed's version only when newer than its own.
            let shell_current = shell::shell_version(env, &current);
            let feed = match shell::read_feed(&source) {
                Err(e) if release::applies(channel, &source, &e) => return release::ask(&shell_current, None, e),
                feed => feed?,
            };
            Ok(shell_offer(&feed, &shell_current)?.map(|version| Newer::InApp(Found { source: rune_source(channel, &version, env), version, asset: None })))
        }
        Mode::Standalone { .. } => {
            let url = channel.manifest().ok_or_else(|| anyhow::anyhow!("update checks are off"))?;
            let source = Source::pick(url, env);
            let manifest = match read_manifest(&source) {
                Err(e) if release::applies(channel, &source, &e) => return release::ask(&current, Some(platform), e),
                manifest => manifest?,
            };
            Ok(compare(&manifest, platform, &current)?.map(|asset| Newer::InApp(Found { version: manifest.version, asset: Some(asset), source })))
        }
    }
}

fn check(channel: Channel) {
    let started = epoch();
    let Some(mode) = MODE.get().cloned() else { return };
    std::thread::spawn(move || {
        let result = find(&mode, channel);
        if !still_current(started) {
            log::info!("[updater] check dropped; the channel changed");
            return;
        }
        match result {
            Ok(Some(Newer::Manual { version, page })) => {
                log::info!("[updater] {version} is available from its release page only");
                lock(&FOUND).take();
                report(Phase::Manual { version, page });
            }
            Ok(Some(Newer::InApp(found))) => {
                let version = found.version.clone();
                log::info!("[updater] {version} is available");
                *lock(&FOUND) = Some(found);
                report(Phase::Available { version });
            }
            Ok(None) => {
                log::info!("[updater] up to date");
                report(Phase::UpToDate);
            }
            Err(e) => fail(Step::Check, &e),
        }
    });
}

/// Where a download lands before it is unpacked: the classic install root, or the folder
/// beside the standalone exe, so the archive and the install share a filesystem.
fn download_dir(mode: &Mode) -> PathBuf {
    match mode {
        Mode::Classic { root, .. } => root.clone(),
        Mode::Standalone { exe } => exe.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")),
    }
}

fn download() {
    let started = epoch();
    let Some(found) = lock(&FOUND).take() else { return };
    let Some(mode) = MODE.get().cloned() else { return };
    let dir = download_dir(&mode);
    std::thread::spawn(move || {
        let mut last = 0u8;
        // Classic mode learns the archive of the shell's version only now.
        let asset = match &found.asset {
            Some(asset) => Ok(asset.clone()),
            None => troupe_update::platform_key()
                .ok_or_else(|| anyhow::anyhow!("no Rune build for this computer"))
                .and_then(|platform| asset_for_version(&read_manifest(&found.source)?, platform, &found.version)),
        };
        let archive = asset.and_then(|asset| {
            let archive = read_archive(&found.source, &asset, &dir, |got, total| {
                let p = model::updater::percent(got, total);
                if p != last {
                    last = p;
                    post(move |s| s.updater_progress(p));
                }
            })?;
            Ok((asset, archive))
        });
        if !still_current(started) {
            log::info!("[updater] download dropped; the channel changed");
            return;
        }
        let result = archive.and_then(|(asset, archive)| place(&mode, &found.version, &asset, archive.path(), &public_key()?));
        match result {
            Ok(ready) => {
                if !keep_ready(started, ready) {
                    log::info!("[updater] download dropped; the channel changed");
                    return;
                }
                log::info!("[updater] Rune {} is ready to install", found.version);
                report(Phase::Ready { version: found.version.clone() });
            }
            Err(e) => {
                if still_current(started) {
                    fail(Step::Download, &e);
                    restore_found(started, found);
                } else {
                    log::info!("[updater] download dropped; the channel changed");
                }
                return;
            }
        }
        restore_found(started, found);
    });
}

/// Verifies `archive` and unpacks it where `mode` installs. A failed check unpacks nothing.
fn place(mode: &Mode, version: &str, asset: &Asset, archive: &Path, key: &minisign_verify::PublicKey) -> anyhow::Result<Ready> {
    match mode {
        Mode::Classic { root, .. } => {
            let installed = troupe_update::install_file(root, version, asset, archive, key)?;
            if installed == Installed::Already {
                log::info!("[updater] Rune {version} was already installed");
            }
            Ok(Ready::Classic { root: root.clone(), version: version.to_owned(), remove: installed == Installed::New })
        }
        Mode::Standalone { exe } => Ok(Ready::Standalone { staging: stage_file(exe, version, asset, archive, key)? }),
    }
}

/// Verifies and unpacks into `<exe dir>/.update-<version>/`, replacing an earlier attempt.
pub fn stage(exe: &Path, version: &str, asset: &Asset, bytes: &[u8], key: &minisign_verify::PublicKey) -> anyhow::Result<PathBuf> {
    if !troupe_update::is_version(version) {
        anyhow::bail!("not a semver version");
    }
    troupe_update::verify(bytes, asset, key)?;
    let staging = make_staging(exe, version)?;
    finish_staging(&staging, || troupe_update::unpack(bytes, asset.file.ends_with(".zip"), &staging))?;
    Ok(staging)
}

/// Verifies the archive file and unpacks it into `<exe dir>/.update-<version>/`, replacing an
/// earlier attempt. The archive streams from disk, so it is never held in memory.
pub fn stage_file(exe: &Path, version: &str, asset: &Asset, archive: &Path, key: &minisign_verify::PublicKey) -> anyhow::Result<PathBuf> {
    if !troupe_update::is_version(version) {
        anyhow::bail!("not a semver version");
    }
    troupe_update::verify_file(archive, asset, key)?;
    let staging = make_staging(exe, version)?;
    finish_staging(&staging, || troupe_update::unpack_file(archive, asset.file.ends_with(".zip"), &staging))?;
    Ok(staging)
}

/// A fresh `<exe dir>/.update-<version>/`, clearing an earlier download of the same version.
fn make_staging(exe: &Path, version: &str) -> anyhow::Result<PathBuf> {
    use anyhow::Context as _;
    let dir = exe.parent().ok_or_else(|| anyhow::anyhow!("the app has no folder"))?;
    let staging = dir.join(format!("{STAGING_PREFIX}{version}"));
    if staging.exists() {
        if !is_staging(&staging) {
            anyhow::bail!("a folder not made by the updater is in the way of the download");
        }
        std::fs::remove_dir_all(&staging).context("cannot clear an earlier download")?;
    }
    std::fs::create_dir(&staging).context("cannot create the update folder beside the app")?;
    Ok(staging)
}

/// Marks the staging folder and unpacks into it; a failure removes the folder.
fn finish_staging(staging: &Path, unpack: impl FnOnce() -> anyhow::Result<()>) -> anyhow::Result<()> {
    use anyhow::Context as _;
    let unpacked = std::fs::write(staging.join(STAGING_MARKER), b"")
        .context("cannot mark the update folder")
        .and_then(|()| unpack());
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(staging);
        return Err(e);
    }
    Ok(())
}

/// Swaps each staged file over its namesake beside the exe, keeping `<name>.old`. A failure
/// undoes the files already swapped: a replaced file gets its `.old` back, a file the update
/// added is deleted. A rollback failure is logged and added to the returned error.
pub fn swap_in(exe: &Path, staging: &Path) -> anyhow::Result<()> {
    use anyhow::Context as _;
    let dir = exe.parent().ok_or_else(|| anyhow::anyhow!("the app has no folder"))?;
    let mut names: Vec<String> = std::fs::read_dir(staging)
        .context("cannot read the update folder")?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name != STAGING_MARKER)
        .collect();
    names.sort();
    let mut done: Vec<(String, PathBuf, Swapped)> = Vec::new();
    for name in names {
        let target = dir.join(&name);
        let result = std::fs::read(staging.join(&name))
            .with_context(|| format!("cannot read the new {name}"))
            .and_then(|bytes| troupe_update::replace_file(&target, &bytes));
        match result {
            Ok(swapped) => done.push((name, target, swapped)),
            Err(e) => {
                let mut stuck = Vec::new();
                for (done_name, target, swapped) in done.into_iter().rev() {
                    if let Err(undo) = troupe_update::rollback(&target, &swapped) {
                        log::error!("[updater] cannot roll back {done_name}: {}", redact(&format!("{undo:#}")));
                        stuck.push(done_name);
                    }
                }
                let e = e.context(format!("cannot replace {name}"));
                if stuck.is_empty() {
                    return Err(e);
                }
                stuck.reverse();
                return Err(e.context(format!("could not undo {}; reinstall Rune", stuck.join(", "))));
            }
        }
    }
    let _ = std::fs::remove_dir_all(staging);
    Ok(())
}

/// Install and restart.
fn install_now(s: &mut State, tx: &mut Tx) {
    let (Some(mode), Some(ready)) = (MODE.get(), lock(&READY).clone()) else { return };
    let relaunch = match (mode, ready) {
        // The classic exe (or its AppImage) the switch back would start, told to apply the shell
        // update first; its handoff then opens the install of the shell's new version.
        (Mode::Classic { classic, .. }, Ready::Classic { .. }) => classic
            .target()
            .map(|exe| Relaunch::Classic(Pending { exe, stale: classic.stale.clone() }))
            .map_err(|why| anyhow::anyhow!("{why}")),
        (Mode::Standalone { exe }, Ready::Standalone { staging }) => swap_in(exe, &staging).map(|()| Relaunch::Rune(exe.clone())),
        _ => Err(anyhow::anyhow!("the download does not match this install")),
    };
    match relaunch {
        Ok(relaunch) => {
            log::info!("[updater] installed; restarting");
            *lock(&PENDING) = Some(relaunch);
            crate::quit::after_saves(s, tx);
        }
        Err(e) => {
            let message = redact(&format!("{e:#}"));
            log::warn!("[updater] install failed: {message}");
            s.updater_report(Phase::Failed { step: Step::Install, message });
        }
    }
}

/// Starts what Install and restart queued, once; called after the server stopped.
pub fn launch_pending() {
    let Some(relaunch) = lock(&PENDING).take() else { return };
    let result = match &relaunch {
        Relaunch::Classic(pending) => crate::switch_back::launch_with(pending, &[(APPLY_UPDATE_ENV, "1")]),
        Relaunch::Rune(exe) => Command::new(exe)
            .env(UPDATE_WAIT_ENV, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ()),
    };
    match result {
        Ok(()) => log::info!("[updater] started the updated app"),
        Err(e) => log::error!("[updater] cannot start the updated app: {}", e.kind()),
    }
}

/// A start an update launched waits for the old process to end before taking the instance.
pub fn wait_for_previous() {
    if std::env::var_os(UPDATE_WAIT_ENV).is_some() {
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Removes the folder a dropped download unpacked. An install that was already there, the
/// running copy, and a folder the updater did not make are left alone.
fn remove_placed(ready: &Ready) {
    match ready {
        Ready::Classic { remove: true, root, version } => remove_classic_install(root, version),
        Ready::Standalone { staging } => remove_staging(staging),
        Ready::Classic { remove: false, .. } => {}
    }
}

fn remove_classic_install(root: &Path, version: &str) {
    if !troupe_update::is_version(version) || !troupe_update::is_installed(root, version) {
        return;
    }
    let dir = root.join(version);
    if exe_is_inside(&dir) {
        log::warn!("[updater] left the running install in place");
        return;
    }
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => log::info!("[updater] removed the dropped install"),
        Err(e) => log::warn!("[updater] cannot remove the dropped install: {}", e.kind()),
    }
}

fn remove_staging(staging: &Path) {
    if !is_staging(staging) {
        return;
    }
    if let Err(e) = std::fs::remove_dir_all(staging) {
        log::warn!("[updater] cannot remove the dropped download: {}", e.kind());
    }
}

fn exe_is_inside(dir: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let Ok(exe) = exe.canonicalize() else { return false };
    let Ok(dir) = dir.canonicalize() else { return false };
    exe.starts_with(dir)
}

/// A folder `stage` made: named `.update-<semver>` and holding the marker.
fn is_staging(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let versioned = name.strip_prefix(STAGING_PREFIX).is_some_and(troupe_update::is_version);
    versioned && path.is_dir() && path.join(STAGING_MARKER).is_file()
}

/// Removes the `.old` files and staging folders an earlier update left beside the exe: only
/// `<archive file>.old` and folders `is_staging` recognises.
fn remove_leftovers(exe: &Path) {
    let Some(dir) = exe.parent() else { return };
    let olds: Vec<String> = troupe_update::archive_names().iter().map(|n| format!("{n}.old")).collect();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let removed = if olds.contains(&name) && path.is_file() {
            std::fs::remove_file(&path)
        } else if is_staging(&path) {
            std::fs::remove_dir_all(&path)
        } else {
            continue;
        };
        if let Err(e) = removed {
            log::warn!("[updater] cannot remove a leftover from an earlier update: {}", e.kind());
        }
    }
}

#[cfg(test)]
#[path = "updater_tests.rs"]
mod tests;
