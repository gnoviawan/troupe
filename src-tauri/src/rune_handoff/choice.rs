//! The per-device choice (`<data dir>/ui-choice.json`) and the one resolver, [`effective`],
//! that turns it, this app and its installs into how a start goes.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{install, CHOICE_FILE, RUNE_DIR};
use install::Channel;

/// The classic updater's preferences in the data dir (the renderer's Tauri store).
pub const UPDATER_PREFERENCES_FILE: &str = "updater-preferences.json";
const UPDATE_CHANNEL_KEY: &str = "updater.updateChannel";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    React,
    Rune,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiChoice {
    /// The user's explicit choice; absent follows the default.
    #[serde(
        default,
        deserialize_with = "explicit_client",
        skip_serializing_if = "Option::is_none"
    )]
    pub client: Option<Client>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rune_version: Option<String>,
    #[serde(default)]
    pub failed_starts: u32,
    /// The cached kill switch from the release's Rune manifest.
    #[serde(
        default,
        deserialize_with = "known_client",
        skip_serializing_if = "Option::is_none"
    )]
    pub remote_default: Option<Client>,
    /// Fields that a newer build wrote, kept on every write.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

/// `null` is no choice; an unknown client (from a newer build) reads as React, the safe one.
fn explicit_client<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Client>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(match value {
        serde_json::Value::Null => None,
        v if v.as_str() == Some("rune") => Some(Client::Rune),
        _ => Some(Client::React),
    })
}

/// Only a known client counts; anything else is no default.
fn known_client<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Client>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(match value.as_str() {
        Some("rune") => Some(Client::Rune),
        Some("react") => Some(Client::React),
        _ => None,
    })
}

/// What this app is, for [`effective`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    /// The client a device with no explicit choice and no remote default gets.
    pub default: Client,
    /// This app's version; on stable, Rune runs only from the install of the same version.
    pub version: String,
    /// Nightly (and local test) builds: the newest install that has not failed runs, so Rune's
    /// own update to a newer version takes the next start.
    pub newest_fallback: bool,
    /// Whether a Rune build exists for this computer (`platform_key()`).
    pub supported: bool,
}

impl Shell {
    pub fn current() -> Shell {
        let version = env!("CARGO_PKG_VERSION").to_owned();
        Shell {
            default: build_default(),
            newest_fallback: is_nightly(&version) || local_handoff(),
            version,
            supported: install::platform_key().is_some(),
        }
    }
}

/// Rune on builds with the `rune-web` feature (nightly and stable), classic otherwise.
pub fn build_default() -> Client {
    if cfg!(feature = "rune-web") {
        Client::Rune
    } else {
        Client::React
    }
}

/// Stable versions are `X.Y.0` (hotfixes ship as the next minor); nightly ones `X.Y.N`, N > 0,
/// or `X.Y.0-nightly.<date>.<run>.g<sha>` for a nightly built right after a stable tag.
pub fn is_nightly(version: &str) -> bool {
    let version = version.split('+').next().unwrap_or_default();
    let (core, pre) = version.split_once('-').unwrap_or((version, ""));
    pre.starts_with("nightly")
        || core
            .split('.')
            .nth(2)
            .and_then(|patch| patch.parse::<u64>().ok())
            .is_some_and(|patch| patch != 0)
}

/// `TROUPE_RUNE_HANDOFF=1`: a local build that offers Rune.
pub(super) fn local_handoff() -> bool {
    crate::brand_env::value("RUNE_HANDOFF").is_some_and(|v| v.trim() == "1")
}

/// A finished install under `<data dir>/rune/`, as a start sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub version: String,
    /// Rune from this install failed twice at start (its `.failed` marker); it is skipped
    /// until "Use Rune" clears the mark.
    pub failed: bool,
}

/// How a start goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "version", rename_all = "camelCase")]
pub enum Effective {
    /// Hand off to this installed version.
    Rune(String),
    /// The user (or the kill switch, or this computer) wants the classic app.
    Classic,
    /// Rune is wanted and this version is not installed: open classic, fetch it.
    ClassicFetchingRune(String),
    /// Every install this start may run failed twice at start: classic until a new version.
    ClassicAfterFailure,
}

/// The one resolver for a start. `installs` is newest first, as [`install::installs`] returns
/// them. Stable runs only the install of its own version; nightly runs the newest install that
/// has not failed.
pub fn effective(choice: &UiChoice, shell: &Shell, installs: &[Install]) -> Effective {
    if !shell.supported {
        return Effective::Classic;
    }
    let wanted = choice
        .client
        .or(choice.remote_default)
        .unwrap_or(shell.default);
    if wanted == Client::React {
        return Effective::Classic;
    }
    let candidates: Vec<&Install> = installs
        .iter()
        .filter(|i| shell.newest_fallback || i.version == shell.version)
        .collect();
    if candidates.is_empty() {
        return Effective::ClassicFetchingRune(shell.version.clone());
    }
    match candidates.into_iter().find(|i| !i.failed) {
        Some(i) => Effective::Rune(i.version.clone()),
        None => Effective::ClassicAfterFailure,
    }
}

/// Whether the background fetch installs the manifest's `offered` version: on stable the exact
/// match for this app, on nightly any version newer than the newest install. A failed install
/// counts as installed, so it is not fetched again.
pub fn wants_archive(shell: &Shell, installs: &[Install], offered: &str) -> bool {
    if installs.iter().any(|i| i.version == offered) {
        return false;
    }
    if !shell.newest_fallback {
        return offered == shell.version;
    }
    installs
        .first()
        .is_none_or(|newest| crate::server_update::is_newer(offered, &newest.version))
}

/// The shell's update channel from `updater-preferences.json`; stable when unset or unreadable,
/// as in the classic updater.
pub fn update_channel(data_dir: &Path) -> Channel {
    let prefs: Option<serde_json::Value> = fs::read(data_dir.join(UPDATER_PREFERENCES_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    Channel::parse(
        prefs
            .as_ref()
            .and_then(|p| p.get(UPDATE_CHANNEL_KEY))
            .and_then(|v| v.as_str()),
    )
}

/// The channel the handoff fetches Rune from. It follows the build, not the updater's setting:
/// a stable build runs only the Rune of its own release, whose manifest also holds its kill
/// switch, and no stable release carries a nightly build's version.
pub fn handoff_channel(shell: &Shell) -> Channel {
    if is_nightly(&shell.version) {
        Channel::Nightly
    } else {
        Channel::Stable
    }
}

/// A known client name from a manifest's `defaultClient`; anything else is no default.
pub fn parse_client(name: Option<&str>) -> Option<Client> {
    match name.map(str::trim) {
        Some("rune") => Some(Client::Rune),
        Some("react") => Some(Client::React),
        _ => None,
    }
}

/// Serialises this process's read-modify-write of the choice file: the startup handoff and the
/// background fetch each change their own fields of it at the same time.
static CHOICE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Reads the choice, applies `change` and writes it whole when it changed, so a writer keeps
/// the fields another one set meanwhile. Returns the choice as written. A file that exists and
/// cannot be read is an error and stays as it is: a write would drop the user's `client`.
pub fn update_choice(
    data_dir: &Path,
    change: impl FnOnce(&mut UiChoice),
) -> std::io::Result<UiChoice> {
    let _guard = CHOICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let before = try_read_choice(data_dir)?;
    let mut choice = before.clone();
    change(&mut choice);
    if choice != before {
        write_choice(data_dir, &choice)?;
    }
    Ok(choice)
}

/// Caches the release manifest's `defaultClient` (the kill switch) as `remoteDefault`; a
/// manifest without one clears it. The user's explicit `client` is never touched.
pub fn cache_remote_default(data_dir: &Path, default_client: Option<&str>) -> std::io::Result<()> {
    let remote = parse_client(default_client);
    update_choice(data_dir, |c| c.remote_default = remote).map(|_| ())
}

pub fn choice_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CHOICE_FILE)
}

pub fn rune_root(data_dir: &Path) -> PathBuf {
    data_dir.join(RUNE_DIR)
}

/// The choice; a missing or unreadable file is no choice (the default).
pub fn read_choice(data_dir: &Path) -> UiChoice {
    try_read_choice(data_dir).unwrap_or_default()
}

/// [`read_choice`] that tells a file it cannot read (Windows antivirus can hold it for a moment)
/// from no file. Text that is no choice is none: writes are atomic, so there is nothing to keep.
fn try_read_choice(data_dir: &Path) -> std::io::Result<UiChoice> {
    match fs::read(choice_path(data_dir)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(UiChoice::default()),
        Err(e) => Err(e),
    }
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
