//! Local Antigravity CLI (`agy`) detection for the ACP catalog.
//!
//! Since CLI 1.5.0 the Antigravity CLI serves the same ACP server through
//! `agy acp`. A machine that already has that binary on `PATH` or in a known
//! install folder can spawn it without downloading the catalog archive.
//! CLI versions older than 1.5.32, the first one the ACP registry ships, are
//! left for the catalog install path.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::acp::config::resolve_runtime_executable;
use crate::acp::config::runtime_resolution_path;

/// Oldest CLI Troupe launches. `agy acp` exists since 1.5.0, but 1.5.32 is the
/// first version the ACP registry ships; older ones miss fixes Troupe needs,
/// such as saved permission rules in `agy acp` (1.5.30).
const AGY_ACP_FLOOR: (u64, u64, u64) = (1, 5, 32);
/// The binary is over 300 MB: `agy --version` took 7 s from a cold disk cache
/// and 0.4 s after that.
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
const VERSION_MAX_BYTES: usize = 4_096;

fn parse_version_token(token: &str) -> Option<(u64, u64, u64)> {
    let token = token
        .strip_prefix('v')
        .or_else(|| token.strip_prefix('V'))
        .unwrap_or(token);
    let mut parts = token.split(['.', '-', '+']);
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// `(major, minor, patch)` from `agy --version` text.
///
/// Scans the output for the first version-shaped token, so neither a banner
/// line (`Antigravity CLI`) nor trailing commit/metadata lines hide the
/// version. Accepts `1.5.0`, `v1.5.0`, and a prefixed line whose tokens
/// include the version (`agy 1.5.0`). Returns `None` for empty or
/// unparseable text.
#[must_use]
pub(crate) fn parse_agy_version(output: &str) -> Option<(u64, u64, u64)> {
    output
        .lines()
        .find_map(|line| line.split_whitespace().find_map(parse_version_token))
}

/// `true` when the CLI reports a version whose `acp` subcommand Troupe
/// supports (1.5.32 and up).
#[must_use]
pub(crate) fn is_agy_with_acp(output: &str) -> bool {
    parse_agy_version(output).is_some_and(|version| version >= AGY_ACP_FLOOR)
}

pub(crate) fn home_dir() -> Option<PathBuf> {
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

fn push_unique(out: &mut Vec<PathBuf>, candidate: PathBuf) {
    if out.iter().any(|existing| existing == &candidate) {
        return;
    }
    out.push(candidate);
}

/// Where `agy` lands when it is not on PATH: the default folder of Google's
/// `install.ps1` (`%LOCALAPPDATA%\agy\bin`) and `install.sh` (`~/.local/bin`),
/// then `~/.gemini/bin`. Those scripts ignore a failed PATH setup, so the binary
/// can be installed and still not be on PATH.
pub(crate) fn agy_install_dirs(home: Option<&Path>, local_app_data: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(base) = local_app_data {
        dirs.push(base.join("agy").join("bin"));
    }
    if let Some(home) = home {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".gemini").join("bin"));
    }
    dirs
}

/// PATH hit first, then the known install folders. Duplicates are dropped.
fn agy_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(path) = resolve_runtime_executable("agy", &runtime_resolution_path()) {
        push_unique(&mut out, path);
    }
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|dir| cfg!(windows) && !dir.is_empty())
        .map(PathBuf::from);
    for bin in agy_install_dirs(home_dir().as_deref(), local_app_data.as_deref()) {
        #[cfg(windows)]
        let names = ["agy.exe", "agy"];
        #[cfg(not(windows))]
        let names = ["agy"];
        for name in names {
            let candidate = bin.join(name);
            if is_runnable(&candidate) {
                push_unique(&mut out, candidate);
            }
        }
    }
    out
}

fn read_version(path: &Path) -> Result<String, &'static str> {
    read_version_on(path, None)
}

/// [`read_version`] with `search_path` as PATH, where a script finds its
/// interpreter.
pub(crate) fn read_version_on(
    path: &Path,
    search_path: Option<&str>,
) -> Result<String, &'static str> {
    let mut command = Command::new(path);
    if let Some(search_path) = search_path.filter(|p| !p.is_empty()) {
        command.env("PATH", search_path);
    }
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
    let deadline = Instant::now() + VERSION_TIMEOUT;
    let bytes = rx.recv_timeout(VERSION_TIMEOUT).ok();
    // A program can close stdout and keep running, so the exit has the same limit.
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if bytes.is_some() && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("timeout");
            }
            Err(_) => return Err("wait"),
        }
    };
    match bytes {
        Some(bytes) if status.success() => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Some(_) => Err("exit"),
        None => Err("timeout"),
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

/// First runnable `agy` binary whose `--version` reports a CLI with a
/// supported `acp` subcommand (1.5.32+).
///
/// Failures and pre-1.5.32 binaries are skipped. The path itself is not logged.
#[must_use]
pub(crate) fn probe_external_antigravity_cli() -> Option<PathBuf> {
    let candidates = agy_candidates();
    if candidates.is_empty() {
        probe_log_info("[acp-catalog] antigravity cli probe miss reason=absent");
        return None;
    }
    for candidate in candidates {
        match read_version(&candidate) {
            Ok(output) => {
                let version = parse_agy_version(&output);
                if let Some((major, minor, patch)) = version {
                    if is_agy_with_acp(&output) {
                        probe_log_info(&format!(
                            "[acp-catalog] antigravity cli probe hit version={major}.{minor}.{patch}"
                        ));
                        return Some(candidate);
                    }
                    probe_log_info(&format!(
                        "[acp-catalog] antigravity probe skipped reason=unsupported-version version={major}.{minor}.{patch}"
                    ));
                } else {
                    probe_log_info(
                        "[acp-catalog] antigravity probe skipped reason=unparseable-version",
                    );
                }
            }
            Err(reason) => {
                probe_log_warn(&format!(
                    "[acp-catalog] antigravity probe failed reason={reason}"
                ));
            }
        }
    }
    None
}

/// Whether `config` starts the Antigravity CLI's own ACP server (`agy acp`).
/// The older standalone `agy_acp_server` takes no `acp` argument.
#[must_use]
pub(crate) fn is_cli_launch(config: &crate::acp::config::AgentConfig) -> bool {
    config.config_id.as_deref() == Some(crate::acp::antigravity_agent::ANTIGRAVITY_ACP_CONFIG_ID)
        && config.args.first().is_some_and(|arg| arg == "acp")
}

/// The `--gemini-dir` an `agy acp` launch names, when it names one.
#[must_use]
pub(crate) fn gemini_dir_arg(args: &[String]) -> Option<PathBuf> {
    let mut found = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let Some(flag) = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-')) else {
            continue;
        };
        let (name, value) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (flag, None),
        };
        if name != "gemini-dir" && name != "gemini_dir" {
            continue;
        }
        let value = value.or_else(|| rest.next().map(String::as_str));
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            found = Some(PathBuf::from(value));
        }
    }
    found
}
