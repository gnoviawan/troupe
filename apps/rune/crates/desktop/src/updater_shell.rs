//! Classic mode's link to the shell's updater: the shell's channel in
//! `updater-preferences.json` (read at start, written when the user picks one), its feed's
//! version, the Rune manifest of that version, and whether a package manager installed the
//! classic app.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use model::updater::Channel;
use serde_json::Value;
use troupe_update::Asset;

use super::Source;
use crate::switch_back::Classic;

/// Overrides the shell's feed in Classic mode, as `TROUPE_RUNE_MANIFEST_URL` does Rune's.
pub const SHELL_MANIFEST_ENV: &str = "TROUPE_SHELL_MANIFEST_URL";
/// The classic app's version, which its handoff sets on every Rune start.
pub const CLASSIC_VERSION_ENV: &str = "TROUPE_CLASSIC_VERSION";
/// The largest shell feed read.
const MAX_FEED_BYTES: usize = 1024 * 1024;
/// The pacman database, and the names the AUR has carried the classic app under: an Arch
/// package that owns the classic exe updates it.
pub(super) const PACMAN_DB: &str = "/var/lib/pacman/local";
const AUR_PACKAGES: [&str; 2] = ["termul-manager", "troupe"];

/// The data dir holding the shell's settings, and the shell's channel as read at start or last
/// written (0 Stable, 1 Nightly). The classic app is not running meanwhile.
static SHELL_DIR: OnceLock<PathBuf> = OnceLock::new();
static SHELL_CHANNEL: AtomicU8 = AtomicU8::new(0);

/// Reads the shell's channel in `data_dir` and remembers where to write it.
pub(super) fn follow(data_dir: &Path) {
    store_shell_channel(read_shell_channel(data_dir));
    let _ = SHELL_DIR.set(data_dir.to_path_buf());
}

/// The shell's channel in `data_dir`'s `updater-preferences.json`; Stable when unset or
/// unreadable, as in the classic updater.
pub fn read_shell_channel(data_dir: &Path) -> Channel {
    let prefs: Option<Value> = std::fs::read(data_dir.join(model::updater::SHELL_PREFERENCES_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    Channel::from_shell(prefs.as_ref().and_then(|p| p.get(model::updater::SHELL_CHANNEL_KEY)).and_then(Value::as_str))
}

/// Sets the shell's channel, keeping the file's other settings. Written whole through a
/// rename; Off is not a shell channel.
pub fn write_shell_channel(data_dir: &Path, channel: Channel) -> std::io::Result<()> {
    if channel == Channel::Off {
        return Err(std::io::Error::other("Off is not a shell channel"));
    }
    let path = data_dir.join(model::updater::SHELL_PREFERENCES_FILE);
    let mut prefs = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default();
    prefs.insert(model::updater::SHELL_CHANNEL_KEY.into(), Value::from(channel.value()));
    std::fs::create_dir_all(data_dir)?;
    let tmp = data_dir.join(format!("{}.{}.tmp", model::updater::SHELL_PREFERENCES_FILE, std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(&Value::Object(prefs)).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

pub(super) fn store_shell_channel(channel: Channel) {
    SHELL_CHANNEL.store(u8::from(channel == Channel::Nightly), Ordering::Relaxed);
}

pub(super) fn shell_channel() -> Channel {
    if SHELL_CHANNEL.load(Ordering::Relaxed) == 1 { Channel::Nightly } else { Channel::Stable }
}

pub(super) fn set_shell_channel(channel: Channel) -> bool {
    let Some(dir) = SHELL_DIR.get() else { return false };
    match write_shell_channel(dir, channel) {
        Ok(()) => {
            store_shell_channel(channel);
            true
        }
        Err(e) => {
            log::warn!("[updater] cannot save the shell's channel: {}", e.kind());
            false
        }
    }
}

/// Whether a package manager installed the classic app: on Arch, a `termul-manager` or
/// `troupe` package in the pacman database `db` lists the classic exe among its files. An
/// AppImage never is.
pub fn package_managed(classic: &Classic, db: &Path) -> bool {
    if classic.in_mount || classic.image.is_some() {
        return false;
    }
    let Some(owned) = classic.exe.to_str().and_then(|p| p.strip_prefix('/')) else { return false };
    let Ok(entries) = std::fs::read_dir(db) else { return false };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        AUR_PACKAGES.iter().any(|p| name.starts_with(p))
            && std::fs::read_to_string(entry.path().join("files")).is_ok_and(|files| files.lines().any(|l| l == owned))
    })
}

/// The version the shell runs, which its feed is compared against (as the shell's update start
/// does): `TROUPE_CLASSIC_VERSION`, else `own` when an older shell did not set it. The handoff
/// may start a Rune older or newer than the shell (a failed newer install, a background fetch).
pub fn shell_version(env: impl Fn(&str) -> Option<String>, own: &str) -> String {
    match env(CLASSIC_VERSION_ENV).map(|v| troupe_update::normalize_version(v.trim())) {
        Some(version) if troupe_update::is_version(&version) => version,
        Some(_) => {
            log::warn!("[updater] the classic app's version is not a version; comparing against Rune's");
            own.to_owned()
        }
        None => own.to_owned(),
    }
}

/// The version the shell's feed (`latest.json` or `nightly.json`) offers, when it is newer
/// than `current`. The shell installs exactly this version.
pub fn shell_offer(feed: &[u8], current: &str) -> anyhow::Result<Option<String>> {
    use anyhow::Context as _;
    #[derive(serde::Deserialize)]
    struct Feed {
        version: String,
    }
    let feed: Feed = serde_json::from_slice(feed).context("the update feed is not a manifest")?;
    let version = troupe_update::normalize_version(&feed.version);
    if !troupe_update::is_version(&version) {
        anyhow::bail!("the update feed names no version");
    }
    Ok(troupe_update::is_newer(&version, current).then_some(version))
}

/// The Rune archive of `version` from its manifest. A manifest of another version (the moving
/// nightly one ran ahead or behind) has no archive for it yet.
pub fn asset_for_version(manifest: &troupe_update::Manifest, platform: &str, version: &str) -> anyhow::Result<Asset> {
    if troupe_update::normalize_version(&manifest.version) != version {
        anyhow::bail!("the Rune build of version {version} is not published yet");
    }
    Ok(manifest.asset(platform)?.clone())
}

/// Where Classic mode reads the Rune manifest of `version` on `channel`.
pub fn rune_source(channel: Channel, version: &str, env: impl Fn(&str) -> Option<String>) -> Source {
    let channel = if channel == Channel::Nightly { troupe_update::Channel::Nightly } else { troupe_update::Channel::Stable };
    Source::pick(&troupe_update::rune_manifest_url(channel, version), env)
}

pub(super) fn read_feed(source: &Source) -> anyhow::Result<Vec<u8>> {
    use anyhow::Context as _;
    match source {
        Source::Release(url) | Source::Url(url) => troupe_update::fetch::get(url, MAX_FEED_BYTES, |_, _| {}),
        Source::File(path) => std::fs::read(path).context("cannot read the local update feed"),
    }
}
