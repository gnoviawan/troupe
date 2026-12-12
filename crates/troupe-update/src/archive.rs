//! Verifying and unpacking a Rune desktop archive from `rune-nightly.json` or a stable
//! release's `rune-stable.json` (`scripts/rune/rune-nightly-manifest.mjs` writes both). An
//! archive is checked against the manifest's size and sha256 and its minisign signature (the
//! updater key in `tauri.conf.json`) before a byte of it is unpacked. The unpacker takes only the three
//! regular files the packer puts at the archive root, so a path that climbs out, a link or any
//! other entry fails the install. Installs land in `<root>/<version>/` through a staging
//! folder and a rename, so a failed install leaves the folder as it was.

use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path};

use anyhow::{anyhow, bail, Context, Result};
use minisign_verify::PublicKey;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::signature::{verify_signature, verify_signature_file};

/// The project's release downloads; each release carries its Rune manifest.
const RELEASES_URL: &str = "https://github.com/gnoviawan/troupe/releases/download";

/// The shell's update channel (`updater.updateChannel` in `updater-preferences.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Nightly,
}

impl Channel {
    /// `nightly` is nightly; anything else (absent, `stable`, `insider`, unknown) is stable,
    /// the classic updater's default.
    pub fn parse(value: Option<&str>) -> Channel {
        match value.map(|v| v.trim().to_ascii_lowercase()) {
            Some(v) if v == "nightly" => Channel::Nightly,
            _ => Channel::Stable,
        }
    }
}

/// The Rune manifest for `version` on `channel`. Stable reads the immutable
/// `rune-stable.json` on the `v<version>` release, so a shell fetches the archive of its own
/// version; nightly reads the moving `rune-nightly.json` on the `nightly` release.
pub fn rune_manifest_url(channel: Channel, version: &str) -> String {
    match channel {
        Channel::Stable => format!("{RELEASES_URL}/v{version}/rune-stable.json"),
        Channel::Nightly => format!("{RELEASES_URL}/nightly/rune-nightly.json"),
    }
}
/// The marker the install writes last; a version folder without it is not installed.
pub const INSTALLED_MARKER: &str = ".installed";
/// The largest archive the install downloads (a nightly Linux archive is about 120 MB).
pub const MAX_ARCHIVE_BYTES: usize = 512 * 1024 * 1024;
const MANIFEST_SCHEMA: u32 = 1;

#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    pub file: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub version: String,
    pub platforms: HashMap<String, Asset>,
    /// The client a device with no explicit choice gets (`"rune"` or `"react"`): the fleet-wide
    /// kill switch on a stable release. Absent in nightly and older manifests.
    #[serde(default, alias = "defaultClient")]
    pub default_client: Option<String>,
}

/// The manifest's key for this build's OS and CPU; None where no archive is published.
pub fn platform_key() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-x64"),
        ("windows", "x86_64") => Some("windows-x64"),
        ("macos", "aarch64") => Some("macos-aarch64"),
        ("macos", "x86_64") => Some("macos-x64"),
        _ => None,
    }
}

/// The Rune desktop binary's file name in an archive and an install.
pub fn rune_exe_name() -> &'static str {
    if cfg!(windows) {
        "troupe-rune.exe"
    } else {
        "troupe-rune"
    }
}

/// A semver version with nothing a path could use to climb out of the install root.
pub fn is_version(version: &str) -> bool {
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && pre.is_none_or(|pre| {
            !pre.is_empty()
                && !pre.starts_with('.')
                && !pre.contains("..")
                && pre
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        })
}

/// The archive file name the packer writes for `version` on `platform`.
pub fn archive_name(version: &str, platform: &str) -> String {
    let ext = if platform.starts_with("windows-") {
        "zip"
    } else {
        "tar.gz"
    };
    format!("troupe-rune-{version}-{platform}.{ext}")
}

impl Manifest {
    /// The asset for `platform`, after the checks `validateManifest` makes on the parts the
    /// install reads.
    pub fn asset(&self, platform: &str) -> Result<&Asset> {
        if self.schema != MANIFEST_SCHEMA {
            bail!(
                "rune-nightly.json schema {} is not {MANIFEST_SCHEMA}",
                self.schema
            );
        }
        if !is_version(&self.version) {
            bail!("rune-nightly.json version is not a semver version");
        }
        let asset = self
            .platforms
            .get(platform)
            .ok_or_else(|| anyhow!("rune-nightly.json has no {platform} archive"))?;
        if asset.file != archive_name(&self.version, platform) {
            bail!("rune-nightly.json names an unexpected {platform} archive");
        }
        if asset.sha256.len() != 64 || !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("rune-nightly.json {platform} sha256 is not a sha256");
        }
        if asset.size == 0 || asset.size > MAX_ARCHIVE_BYTES as u64 {
            bail!("rune-nightly.json {platform} size is out of range");
        }
        Ok(asset)
    }
}

/// Checks `bytes` against the manifest's size, sha256 and minisign signature.
pub fn verify(bytes: &[u8], asset: &Asset, key: &PublicKey) -> Result<()> {
    if bytes.len() as u64 != asset.size {
        bail!(
            "the archive is {} bytes, the manifest says {}",
            bytes.len(),
            asset.size
        );
    }
    let digest = Sha256::digest(bytes);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    if !hex.eq_ignore_ascii_case(asset.sha256.trim()) {
        bail!("the archive's sha256 does not match the manifest");
    }
    verify_signature(bytes, &asset.signature, key)
}

/// Checks the archive file at `path` against the manifest's size, sha256 and minisign
/// signature. Size and sha256 stream the file, so a 116 MB archive is never buffered whole.
pub fn verify_file(path: &Path, asset: &Asset, key: &PublicKey) -> Result<()> {
    let len = fs::metadata(path)
        .context("cannot read the archive")?
        .len();
    if len != asset.size {
        bail!(
            "the archive is {len} bytes, the manifest says {}",
            asset.size
        );
    }
    let mut file = fs::File::open(path).context("cannot read the archive")?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut read: u64 = 0;
    loop {
        let n = file.read(&mut buf).context("cannot read the archive")?;
        if n == 0 {
            break;
        }
        read += n as u64;
        hasher.update(&buf[..n]);
    }
    if read != asset.size {
        bail!(
            "the archive is {read} bytes, the manifest says {}",
            asset.size
        );
    }
    let hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !hex.eq_ignore_ascii_case(asset.sha256.trim()) {
        bail!("the archive's sha256 does not match the manifest");
    }
    verify_signature_file(path, &asset.signature, key)
}

/// The files an archive may hold, all at its root: the two binaries and `VERSION`.
fn allowed_entry(name: &str) -> bool {
    archive_names().contains(&name)
}

/// Every file name an archive may hold on this OS: the Rune and server exes and `VERSION`.
pub fn archive_names() -> [&'static str; 3] {
    if cfg!(windows) {
        ["troupe-rune.exe", "troupe-server.exe", "VERSION"]
    } else {
        ["troupe-rune", "troupe-server", "VERSION"]
    }
}

/// The entry's file name when it is one plain path component the archive may hold.
fn entry_name(path: &Path) -> Result<String> {
    let mut components = path
        .components()
        .filter(|c| !matches!(c, Component::CurDir));
    let name = match (components.next(), components.next()) {
        (Some(Component::Normal(name)), None) => name.to_string_lossy().into_owned(),
        _ => bail!("the archive holds a path outside its root"),
    };
    if !allowed_entry(&name) {
        bail!("the archive holds an unexpected file");
    }
    Ok(name)
}

/// Writes one archive entry into `dest`, once.
fn write_entry(
    dest: &Path,
    name: &str,
    mut reader: impl Read,
    seen: &mut Vec<String>,
) -> Result<()> {
    if seen.iter().any(|s| s == name) {
        bail!("the archive holds {name} twice");
    }
    seen.push(name.to_owned());
    let path = dest.join(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .with_context(|| format!("cannot create {name}"))?;
    std::io::copy(&mut reader, &mut file).with_context(|| format!("cannot write {name}"))?;
    #[cfg(unix)]
    if name != "VERSION" {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Unpacks a verified archive (`.tar.gz`, or `.zip` when `zip`) into the empty folder `dest`.
/// Only regular files named by `allowed_entry` are taken; anything else fails the unpack.
pub fn unpack(bytes: &[u8], zip: bool, dest: &Path) -> Result<()> {
    unpack_from(Cursor::new(bytes), zip, dest)
}

/// Unpacks the verified archive file at `path` into the empty folder `dest`, streaming it.
pub fn unpack_file(path: &Path, zip: bool, dest: &Path) -> Result<()> {
    let file = fs::File::open(path).context("cannot read the archive")?;
    unpack_from(file, zip, dest)
}

fn unpack_from<R: Read + std::io::Seek>(source: R, zip: bool, dest: &Path) -> Result<()> {
    let mut seen = Vec::new();
    if zip {
        let mut archive = zip::ZipArchive::new(source).context("not a zip archive")?;
        for i in 0..archive.len() {
            let entry = archive.by_index(i)?;
            if entry.is_dir() || entry.is_symlink() || !entry.is_file() {
                bail!("the archive holds an entry that is not a regular file");
            }
            let path = entry
                .enclosed_name()
                .ok_or_else(|| anyhow!("the archive holds a path outside its root"))?;
            let name = entry_name(&path)?;
            write_entry(dest, &name, entry, &mut seen)?;
        }
    } else {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(source));
        for entry in archive.entries().context("not a tar.gz archive")? {
            let entry = entry.context("the archive is damaged")?;
            if entry.header().entry_type() != tar::EntryType::Regular {
                bail!("the archive holds an entry that is not a regular file");
            }
            let name = entry_name(&entry.path().context("the archive holds a bad path")?)?;
            write_entry(dest, &name, entry, &mut seen)?;
        }
    }
    if !seen.iter().any(|s| s == rune_exe_name()) {
        bail!("the archive has no {}", rune_exe_name());
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Installed {
    /// The version was unpacked now.
    New,
    /// The version was already installed; nothing changed.
    Already,
}

/// Whether `<root>/<version>` is a finished install.
pub fn is_installed(root: &Path, version: &str) -> bool {
    is_version(version)
        && root.join(version).join(INSTALLED_MARKER).is_file()
        && root.join(version).join(rune_exe_name()).is_file()
}

/// Installs `version` into `<root>/<version>/` from the archive `bytes`, after `verify`. A
/// version already installed is left alone. A failed check or unpack changes nothing under
/// `root` but its own staging folder, which it removes.
pub fn install(
    root: &Path,
    version: &str,
    asset: &Asset,
    bytes: &[u8],
    key: &PublicKey,
) -> Result<Installed> {
    install_with(
        root,
        version,
        || verify(bytes, asset, key),
        |dest| unpack(bytes, asset.file.ends_with(".zip"), dest),
    )
}

/// Installs `version` into `<root>/<version>/` from the archive file at `archive`, after
/// [`verify_file`]. The archive streams into the install, so it is never held in memory.
pub fn install_file(
    root: &Path,
    version: &str,
    asset: &Asset,
    archive: &Path,
    key: &PublicKey,
) -> Result<Installed> {
    install_with(
        root,
        version,
        || verify_file(archive, asset, key),
        |dest| unpack_file(archive, asset.file.ends_with(".zip"), dest),
    )
}

fn install_with(
    root: &Path,
    version: &str,
    check: impl FnOnce() -> Result<()>,
    unpack_into: impl FnOnce(&Path) -> Result<()>,
) -> Result<Installed> {
    if !is_version(version) {
        bail!("not a semver version");
    }
    if is_installed(root, version) {
        return Ok(Installed::Already);
    }
    check()?;
    fs::create_dir_all(root).context("cannot create the Rune folder")?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let staging = root.join(format!(".staging-{version}-{}-{nanos}", std::process::id()));
    fs::create_dir(&staging).context("cannot create the staging folder")?;
    let result = place(root, version, &staging, unpack_into);
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// Unpacks into `staging`, marks it installed and moves it to `<root>/<version>`.
fn place(
    root: &Path,
    version: &str,
    staging: &Path,
    unpack_into: impl FnOnce(&Path) -> Result<()>,
) -> Result<Installed> {
    unpack_into(staging)?;
    fs::write(staging.join(INSTALLED_MARKER), version)?;
    let target = root.join(version);
    if target.exists() {
        if is_installed(root, version) {
            return Ok(Installed::Already);
        }
        // A folder left by an interrupted install of the same version.
        fs::remove_dir_all(&target).context("cannot clear an unfinished install")?;
    }
    match fs::rename(staging, &target) {
        Ok(()) => Ok(Installed::New),
        // Another process finished the same install first.
        Err(_) if is_installed(root, version) => Ok(Installed::Already),
        Err(e) => Err(anyhow!(e).context("cannot move the install into place")),
    }
}

/// The finished installs under `root`, newest first.
pub fn installed_versions(root: &Path) -> Vec<String> {
    let mut versions: Vec<String> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|v| is_installed(root, v))
        .collect();
    versions.sort_by(|a, b| crate::version::compare_versions(b, a));
    versions
}

/// A staging folder touched more recently than this may belong to an install still unpacking.
const STAGING_GRACE: std::time::Duration = std::time::Duration::from_secs(600);

/// Removes every install under `root` older than `keep`, and leftover staging folders. `keep`
/// and anything newer stay: a newer one may be an update waiting for the next start. A staging
/// folder modified within [`STAGING_GRACE`] stays too. Best effort: a file still in use stays
/// for a later start.
pub fn remove_older_versions(root: &Path, keep: &str) {
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let stale = if name.starts_with(".staging-") {
            entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age >= STAGING_GRACE)
        } else {
            is_version(&name) && crate::version::is_newer(keep, &name)
        };
        if stale && entry.path().is_dir() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}
