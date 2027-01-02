//! On-disk layout of the managed codex-acp installs:
//!
//! ```text
//! <state dir>/acp-registry-binaries/.codex-acp-npm/
//!   <X.Y.Z>/node_modules/...   one activated install per version
//!   <X.Y.Z>/.last-used         touched on each launch
//!   .staging-<uuid>/           an install in progress
//!   .install.lock              serializes installs across processes
//!   last-launch.json           where the last launch found its package
//! ```

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(super) const PACKAGE: &str = "@agentclientprotocol/codex-acp";
const ROOT_NAME: &str = ".codex-acp-npm";
const LAST_USED: &str = ".last-used";
const LAST_LAUNCH: &str = "last-launch.json";
pub(super) const STAGING_PREFIX: &str = ".staging-";
pub(super) const LOCK_FILE: &str = ".install.lock";

/// The install cache of a host state directory. It lives in the ACP install
/// root, which backups skip. Nothing is recorded in that root's manifest, so
/// the catalog never reports these installs.
pub(super) fn root_in(state_dir: &Path) -> PathBuf {
    let root = state_dir
        .join(crate::data_lock::ACP_INSTALL_DIR_NAME)
        .join(ROOT_NAME);
    std::path::absolute(&root).unwrap_or(root)
}

/// An exact `X.Y.Z`. Tags, ranges and prereleases are not pinned.
pub(super) fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(|part| {
        let digits = !part.is_empty()
            && part.len() <= 9
            && part.bytes().all(|b| b.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'));
        digits.then(|| part.parse::<u64>().ok()).flatten()
    });
    let parsed = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(parsed)
}

/// The version of an exactly pinned `@agentclientprotocol/codex-acp@X.Y.Z`.
pub(super) fn pinned_version(spec: &str) -> Option<&str> {
    let version = spec.strip_prefix(PACKAGE)?.strip_prefix('@')?;
    parse_version(version).map(|_| version)
}

pub(super) fn package_dir(prefix: &Path) -> PathBuf {
    prefix
        .join("node_modules")
        .join("@agentclientprotocol")
        .join("codex-acp")
}

fn manifest(dir: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(dir.join("package.json")).ok()?).ok()
}

/// The version in the manifest of a codex-acp package directory.
pub(super) fn installed_version(dir: &Path) -> Option<String> {
    let manifest = manifest(dir)?;
    if manifest.get("name")?.as_str()? != PACKAGE {
        return None;
    }
    Some(manifest.get("version")?.as_str()?.to_string())
}

/// The adapter entry point of the install under `prefix`, when the manifest
/// names this package and `version` and the entry is a file inside it.
pub(super) fn entrypoint(prefix: &Path, version: &str) -> Option<PathBuf> {
    let dir = package_dir(prefix);
    let manifest = manifest(&dir)?;
    if manifest.get("name")?.as_str()? != PACKAGE || manifest.get("version")?.as_str()? != version {
        return None;
    }
    let bin = manifest.get("bin")?;
    let entry = bin.as_str().or_else(|| bin.get("codex-acp")?.as_str())?;
    let entry = entry.strip_prefix("./").unwrap_or(entry);
    if entry.is_empty() || entry.contains([':', '\\']) {
        return None;
    }
    let relative = Path::new(entry);
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let path = dir.join(relative);
    let resolved = fs::canonicalize(&path).ok()?;
    (resolved.starts_with(fs::canonicalize(&dir).ok()?) && resolved.is_file()).then_some(path)
}

/// Whether the adapter under `prefix` depends on the bundled Codex.
pub(super) fn bundles_codex(prefix: &Path) -> bool {
    manifest(&package_dir(prefix))
        .is_some_and(|manifest| manifest.pointer("/dependencies/@openai~1codex").is_some())
}

/// `(platform package, target triple, executable)` of the bundled Codex, as
/// `@openai/codex/bin/codex.js` maps them.
fn platform_target(os: &str, arch: &str) -> Option<(String, String, &'static str)> {
    let (npm_arch, triple_arch) = match arch {
        "x86_64" => ("x64", "x86_64"),
        "aarch64" => ("arm64", "aarch64"),
        _ => return None,
    };
    let (npm_os, triple_os, exe) = match os {
        "linux" => ("linux", "unknown-linux-musl", "codex"),
        "macos" => ("darwin", "apple-darwin", "codex"),
        "windows" => ("win32", "pc-windows-msvc", "codex.exe"),
        _ => return None,
    };
    Some((
        format!("codex-{npm_os}-{npm_arch}"),
        format!("{triple_arch}-{triple_os}"),
        exe,
    ))
}

/// The native Codex executable bundled with the codex-acp package in `dir`.
/// The native file is used directly: killing it stops Codex, and a missing
/// optional dependency is not mistaken for a signed-out exit code.
pub(super) fn bundled_codex(dir: &Path) -> Option<PathBuf> {
    let (package, triple, exe) = platform_target(std::env::consts::OS, std::env::consts::ARCH)?;
    // Node resolves `@openai/codex` from the adapter's directory upward.
    let modules: Vec<PathBuf> = dir
        .ancestors()
        .take(8)
        .filter(|path| path.file_name().is_none_or(|name| name != "node_modules"))
        .map(|path| path.join("node_modules"))
        .collect();
    let codex = modules
        .iter()
        .map(|modules| modules.join("@openai").join("codex"))
        .find(|codex| codex.join("package.json").is_file())?;
    let mut vendors = vec![codex
        .join("node_modules")
        .join("@openai")
        .join(&package)
        .join("vendor")];
    vendors.extend(
        modules
            .iter()
            .map(|modules| modules.join("@openai").join(&package).join("vendor")),
    );
    vendors.push(codex.join("vendor"));
    vendors.iter().find_map(|vendor| {
        let base = vendor.join(&triple);
        // Older releases kept the executable in `codex/`.
        ["bin", "codex"]
            .iter()
            .map(|sub| base.join(sub).join(exe))
            .find(|path| path.is_file())
    })
}

#[cfg(test)]
pub(super) fn bundled_codex_path_for_test(prefix: &Path) -> PathBuf {
    let (package, triple, exe) =
        platform_target(std::env::consts::OS, std::env::consts::ARCH).unwrap();
    prefix
        .join("node_modules/@openai")
        .join(package)
        .join("vendor")
        .join(triple)
        .join("bin")
        .join(exe)
}

pub(super) fn mark_used(prefix: &Path) {
    if let Err(error) = fs::write(prefix.join(LAST_USED), b"") {
        log::debug!(
            "[codex-install] could not record the last use ({:?})",
            error.kind()
        );
    }
}

/// Installed versions under `root`, most recently used first.
pub(super) fn installed(root: &Path) -> Vec<(String, SystemTime)> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<(String, SystemTime)> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let version = entry.file_name().into_string().ok()?;
            parse_version(&version)?;
            let used = fs::metadata(entry.path().join(LAST_USED))
                .or_else(|_| entry.metadata())
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some((version, used))
        })
        .collect();
    found.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| parse_version(&b.0).cmp(&parse_version(&a.0)))
    });
    found
}

/// Where the last launch's package is. Holds a path only.
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct LastLaunch {
    package_dir: PathBuf,
}

fn read_last_launch(root: &Path) -> Option<PathBuf> {
    let bytes = fs::read(root.join(LAST_LAUNCH)).ok()?;
    let last: LastLaunch = serde_json::from_slice(&bytes).ok()?;
    last.package_dir.is_absolute().then_some(last.package_dir)
}

pub(super) fn record_last_launch(root: &Path, dir: &Path) {
    if read_last_launch(root).as_deref() == Some(dir) {
        return;
    }
    let record = LastLaunch {
        package_dir: dir.to_path_buf(),
    };
    let written = super::create_root(root).and_then(|()| {
        let bytes = serde_json::to_vec(&record).map_err(std::io::Error::other)?;
        crate::acp::atomic_file::replace(&root.join(LAST_LAUNCH), &bytes)
    });
    if let Err(error) = written {
        log::warn!(
            "[codex-install] could not record the last launch ({:?})",
            error.kind()
        );
    }
}

/// The bundled Codex of the last launch, else of the most recently used
/// install.
pub(super) fn find_bundled_codex(root: &Path) -> Option<PathBuf> {
    let last = read_last_launch(root)
        .filter(|dir| installed_version(dir).is_some())
        .and_then(|dir| bundled_codex(&dir));
    last.or_else(|| {
        installed(root).into_iter().find_map(|(version, _)| {
            let prefix = root.join(&version);
            entrypoint(&prefix, &version)?;
            bundled_codex(&package_dir(&prefix))
        })
    })
}
