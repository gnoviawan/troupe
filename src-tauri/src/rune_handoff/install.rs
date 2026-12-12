//! Fetching a Rune desktop archive from the channel's Rune manifest and installing it. The manifest
//! parse, the size, sha256 and minisign checks, the unpacker and the versioned install live in
//! the shared `troupe-update` crate (the Rune desktop updater uses them too); this module adds
//! the updater key from `tauri.conf.json`, the manifest source and the async download.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures::StreamExt;
use minisign_verify::PublicKey;

use crate::server_update::{resolve_public_key, validate_binary_url};

pub use troupe_update::archive::{
    install, installed_versions, is_installed, platform_key, remove_older_versions, rune_exe_name,
    rune_manifest_url, Asset, Channel, Installed, Manifest, MAX_ARCHIVE_BYTES,
};
#[cfg(test)]
pub use troupe_update::archive::is_version;
// Only the unix test reads the unpacker directly (the fixtures' names are unix names).
#[cfg(all(test, unix))]
pub use troupe_update::archive::unpack;

use super::{Install, Shell};

/// The file in `<root>/<version>/` that marks an install whose Rune failed twice at start.
const FAILED_MARKER: &str = ".failed";

/// The finished installs under `root`, newest first, with their failure marks.
pub fn installs(root: &Path) -> Vec<Install> {
    installed_versions(root)
        .into_iter()
        .map(|version| Install {
            failed: root.join(&version).join(FAILED_MARKER).is_file(),
            version,
        })
        .collect()
}

/// Marks `version` failed, then removes every failed install but the newest. That one stays so
/// the background fetch does not download it again; older ones are never offered again.
pub fn mark_failed(root: &Path, version: &str) -> std::io::Result<()> {
    fs::write(root.join(version).join(FAILED_MARKER), b"")?;
    for old in installs(root).into_iter().filter(|i| i.failed).skip(1) {
        let _ = fs::remove_dir_all(root.join(old.version));
    }
    Ok(())
}

/// Clears every failure mark, so each install is tried again.
pub fn clear_failed(root: &Path) {
    for version in installed_versions(root) {
        let _ = fs::remove_file(root.join(version).join(FAILED_MARKER));
    }
}

/// The updater's minisign key from `tauri.conf.json` (`plugins.updater.pubkey`), set once at
/// startup. Debug builds take `TROUPE_RUNE_PUBKEY` over it, for local test archives.
static PUBKEY: OnceLock<String> = OnceLock::new();

pub fn set_public_key(outer_b64: &str) {
    let _ = PUBKEY.set(outer_b64.to_owned());
}

pub fn public_key() -> Result<PublicKey> {
    #[cfg(debug_assertions)]
    if let Some(key) = crate::brand_env::value("RUNE_PUBKEY").filter(|k| !k.trim().is_empty()) {
        return resolve_public_key(&key);
    }
    let outer = PUBKEY
        .get()
        .ok_or_else(|| anyhow!("the updater public key is not configured"))?;
    resolve_public_key(outer)
}

/// How long a download may go without a byte before it is cut off. A slow download that keeps
/// arriving runs to the end: the archive is over 100 MB, which a total limit cut off on slow
/// links (#2731).
const STALL: Duration = Duration::from_secs(60);

pub(super) fn client(stall: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("troupe-rune-handoff")
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(stall)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| client(STALL))
}

/// The archive download's bytes so far and its size (0 when unknown), for the Settings row.
static RECEIVED: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);

pub fn progress() -> (u64, u64) {
    (
        RECEIVED.load(Ordering::Relaxed),
        TOTAL.load(Ordering::Relaxed),
    )
}

pub(super) fn report(received: u64, total: u64) {
    RECEIVED.store(received, Ordering::Relaxed);
    TOTAL.store(total, Ordering::Relaxed);
}

/// Where the manifest comes from: the project's release ([`rune_manifest_url`] for the
/// shell's channel and version), or the `TROUPE_RUNE_MANIFEST_URL` override.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Release(String),
    Url(String),
    File(PathBuf),
}

impl Source {
    /// The override when set, else the release manifest for `shell` on `channel`.
    pub fn for_shell(shell: &Shell, channel: Channel) -> Source {
        match crate::brand_env::value("RUNE_MANIFEST_URL").map(|v| v.trim().to_owned()) {
            Some(v) if v.starts_with("https://") || v.starts_with("http://") => Source::Url(v),
            Some(v) if !v.is_empty() => {
                Source::File(PathBuf::from(v.strip_prefix("file://").unwrap_or(&v)))
            }
            _ => Source::release(shell, channel),
        }
    }

    /// The release manifest for `shell` on `channel`: on stable the immutable manifest of the
    /// shell's own release, on nightly the moving one.
    pub fn release(shell: &Shell, channel: Channel) -> Source {
        Source::Release(rune_manifest_url(channel, &shell.version))
    }
}

async fn get(url: &str, cap: usize) -> Result<Vec<u8>> {
    get_with(http_client(), url, cap, |_, _| {}).await
}

/// Reads `url` into memory, at most `cap` bytes, reporting `(received, total)` as it goes.
pub(super) async fn get_with(
    client: &reqwest::Client,
    url: &str,
    cap: usize,
    mut progress: impl FnMut(u64, u64),
) -> Result<Vec<u8>> {
    let response = client
        .get(url)
        .send()
        .await
        .context("the download failed")?;
    if !response.status().is_success() {
        bail!("the download returned HTTP {}", response.status());
    }
    if response
        .content_length()
        .is_some_and(|len| len > cap as u64)
    {
        bail!("the download is larger than {cap} bytes");
    }
    let total = response.content_length().unwrap_or(0);
    let mut buf = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("the download was cut off")?;
        if buf.len() + chunk.len() > cap {
            bail!("the download is larger than {cap} bytes");
        }
        buf.extend_from_slice(&chunk);
        progress(buf.len() as u64, total);
    }
    Ok(buf)
}

pub async fn fetch_manifest(source: &Source) -> Result<Manifest> {
    let bytes = match source {
        Source::Release(url) | Source::Url(url) => get(url, 1024 * 1024).await?,
        Source::File(path) => fs::read(path).context("cannot read the local Rune manifest")?,
    };
    serde_json::from_slice(&bytes).context("the Rune manifest is not a manifest")
}

/// Downloads `asset`. `show` feeds the Settings row's progress; only the foreground "Use
/// Rune" install sets it, so a background download never moves the row (#2793).
pub async fn fetch_archive(source: &Source, asset: &Asset, show: bool) -> Result<Vec<u8>> {
    match source {
        Source::Release(_) | Source::Url(_) => {
            // Only the project's releases; a local override may point anywhere.
            if matches!(source, Source::Release(_)) {
                validate_binary_url(&asset.url)?;
            }
            if show {
                report(0, asset.size);
            }
            get_with(http_client(), &asset.url, MAX_ARCHIVE_BYTES, |got, len| {
                if show {
                    report(got, if len > 0 { len } else { asset.size })
                }
            })
            .await
        }
        // A local manifest's archives sit beside it, under the names it gives.
        Source::File(path) => {
            let dir = path.parent().unwrap_or(Path::new("."));
            fs::read(dir.join(&asset.file)).context("cannot read the local archive")
        }
    }
}

/// Whether `shell` may run the manifest's `offered` version: on stable only its own version,
/// on nightly any.
pub fn runs_on(shell: &Shell, offered: &str) -> bool {
    shell.newest_fallback || offered == shell.version
}

/// The foreground "Use Rune" install: downloads and installs the manifest's archive for this
/// platform into `root`, reporting progress from 0. On stable the manifest must be this app's
/// own version. Returns the manifest's version.
pub async fn fetch_and_install(
    root: &Path,
    source: &Source,
    shell: &Shell,
) -> Result<(String, Installed)> {
    // A retry starts from 0, not from where the last attempt stopped (#2793).
    report(0, 0);
    let platform = platform_key().ok_or_else(|| anyhow!("no Rune build for this computer"))?;
    let manifest = fetch_manifest(source).await?;
    if !runs_on(shell, &manifest.version) {
        bail!("the Rune manifest is not for this Troupe version");
    }
    let asset = manifest.asset(platform)?.clone();
    if is_installed(root, &manifest.version) {
        return Ok((manifest.version, Installed::Already));
    }
    let key = public_key()?;
    let bytes = fetch_archive(source, &asset, true).await?;
    let installed = install(root, &manifest.version, &asset, &bytes, &key)?;
    Ok((manifest.version, installed))
}
