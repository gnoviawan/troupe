//! OpenCode 2 detection for the ACP catalog.
//!
//! OpenCode 2 still speaks ACP protocol version 1 through `opencode acp`.
//! A machine that already has that binary on `PATH` or under `~/.opencode/bin`
//! can spawn it without downloading the catalog archive. Version 1.x is
//! left for the catalog install path.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::acp::config::resolve_runtime_executable;
use crate::acp::config::runtime_resolution_path;

/// Major version this probe accepts. OpenCode 3 would need its own check.
const OPENCODE_V2_MAJOR: u64 = 2;
const VERSION_TIMEOUT: Duration = Duration::from_secs(2);
const VERSION_MAX_BYTES: usize = 4_096;
/// How many PATH matches are asked for their version.
const MAX_PATH_CANDIDATES: usize = 4;
const MAX_VERSION_CHARS: usize = 64;

/// An OpenCode 2 binary found on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExternalOpenCode {
    pub path: PathBuf,
    /// What `--version` printed, without the `v`.
    pub version: String,
}

/// The version token of `opencode --version` text, without its `v`.
fn version_token(output: &str) -> Option<&str> {
    let token = output.lines().find(|line| !line.trim().is_empty())?;
    let token = token.split_whitespace().next_back()?.trim();
    Some(token.strip_prefix('v').unwrap_or(token))
}

/// The full version from `opencode --version` text: `opencode v2.7.0` gives
/// `2.7.0`. `None` when the text holds no version.
#[must_use]
pub(crate) fn parse_opencode_version(output: &str) -> Option<String> {
    parse_opencode_major(output)?;
    let token = version_token(output)?;
    let plain = token
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'));
    (plain && token.len() <= MAX_VERSION_CHARS).then(|| token.to_string())
}

/// `true` when `version` is that of an OpenCode before 2. Text that holds no
/// version is not.
#[must_use]
pub(crate) fn is_before_v2(version: &str) -> bool {
    parse_opencode_major(version).is_some_and(|major| major < OPENCODE_V2_MAJOR)
}

/// Major version from `opencode --version` text.
///
/// Accepts `2.0.25`, `v2.0.25`, and a prefixed line whose last token is the
/// version (`opencode 2.0.25`). Returns `None` for empty or unparseable text.
#[must_use]
pub(crate) fn parse_opencode_major(output: &str) -> Option<u64> {
    let token = version_token(output)?;
    let major = token.split(['.', '-', '+']).next()?;
    if major.is_empty() {
        return None;
    }
    major.parse().ok()
}

/// `true` when `output` reports OpenCode major version 2.
#[must_use]
pub(crate) fn is_opencode_v2(output: &str) -> bool {
    parse_opencode_major(output) == Some(OPENCODE_V2_MAJOR)
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    #[cfg(not(any(unix, windows)))]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    home
}

fn is_runnable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.is_file()
            && std::fs::metadata(path)
                .ok()
                .is_some_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Two links to one file are one candidate.
fn push_unique(out: &mut Vec<PathBuf>, candidate: PathBuf) {
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if out
        .iter()
        .any(|existing| existing == &candidate || real(existing) == real(&candidate))
    {
        return;
    }
    out.push(candidate);
}

fn opencode_candidates() -> Vec<PathBuf> {
    candidates_in(&runtime_resolution_path(), home_dir())
}

/// Every PATH hit in order, then `~/.opencode/bin`. Duplicates are dropped.
/// OpenCode 1 and 2 share the command name, so a 1.x hit can hide a 2.x one.
fn candidates_in(path: &str, home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in std::env::split_paths(path) {
        if out.len() == MAX_PATH_CANDIDATES {
            break;
        }
        let Ok(one) = std::env::join_paths([dir]) else {
            continue;
        };
        if let Some(found) = resolve_runtime_executable("opencode", &one.to_string_lossy()) {
            push_unique(&mut out, found);
        }
    }
    if let Some(home) = home {
        let bin = home.join(".opencode").join("bin");
        #[cfg(windows)]
        let names = ["opencode.exe", "opencode"];
        #[cfg(not(windows))]
        let names = ["opencode"];
        for name in names {
            let candidate = bin.join(name);
            if is_runnable(&candidate) {
                push_unique(&mut out, candidate);
            }
        }
    }
    out
}

pub(crate) fn read_version(path: &Path) -> Result<String, &'static str> {
    let mut command = Command::new(path);
    crate::process_util::background_command_hygiene(&mut command);
    let mut child = command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "spawn")?;
    let mut stdout = child.stdout.take().ok_or("no-stdout")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0_u8; 512];
        while buf.len() < VERSION_MAX_BYTES {
            match stdout.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    let room = VERSION_MAX_BYTES - buf.len();
                    buf.extend_from_slice(&chunk[..n.min(room)]);
                }
                Err(_) => break,
            }
        }
        let _ = tx.send(buf);
    });
    let bytes = match rx.recv_timeout(VERSION_TIMEOUT) {
        Ok(bytes) => bytes,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("timeout");
        }
    };
    match child.wait() {
        Ok(status) if status.success() => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Ok(_) => Err("exit"),
        Err(_) => Err("wait"),
    }
}

fn probe_log_info(message: &str) {
    log::info!("{message}");
    tracing::info!("{message}");
}

fn probe_log_warn(message: &str) {
    log::warn!("{message}");
    tracing::warn!("{message}");
}

/// First runnable OpenCode binary whose `--version` reports major 2.
///
/// Failures and 1.x binaries are skipped. The path itself is not logged.
#[must_use]
pub(crate) fn probe_external_opencode_v2() -> Option<ExternalOpenCode> {
    first_v2(opencode_candidates(), read_version)
}

fn first_v2(
    candidates: Vec<PathBuf>,
    read: impl Fn(&Path) -> Result<String, &'static str>,
) -> Option<ExternalOpenCode> {
    if candidates.is_empty() {
        probe_log_info("[acp-catalog] opencode v2 probe miss reason=absent");
        return None;
    }
    for candidate in candidates {
        match read(&candidate) {
            Ok(output) => match parse_opencode_version(&output).filter(|v| is_opencode_v2(v)) {
                Some(version) => {
                    probe_log_info(&format!("[acp-opencode] found external OpenCode {version}"));
                    return Some(ExternalOpenCode {
                        path: candidate,
                        version,
                    });
                }
                None => {
                    probe_log_info("[acp-catalog] opencode probe skipped reason=not-v2");
                }
            },
            Err(reason) => {
                probe_log_warn(&format!(
                    "[acp-catalog] opencode probe failed reason={reason}"
                ));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
