//! Where a managed Claude install keeps its adapter and the Claude CLI that
//! comes with it: the SDK's platform package of an npm install, or the `claude`
//! beside the standalone executable.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::acp::config::{resolve_runtime_executable, AgentConfig};

/// Written by the installer into the directory of a standalone install whose
/// archive matched the catalog's sha256.
pub(crate) const STANDALONE_RECORD: &str = "troupe-claude-standalone.json";

const CLI_FILE: &str = if cfg!(windows) {
    "claude.exe"
} else {
    "claude"
};

/// What the installer verified of a standalone install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StandaloneRecord {
    pub(crate) version: String,
    /// The executable's file name, beside the record.
    pub(crate) command: String,
    pub(crate) sha256: String,
}

/// How the managed adapter was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InstallKind {
    Npm,
    Standalone,
}

pub(crate) fn cli_file_name() -> &'static str {
    CLI_FILE
}

pub(super) fn agent_dir(install_root: &Path) -> PathBuf {
    install_root.join("claude-acp")
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Whether this Linux runs on musl. A glibc build of Troupe can still run
/// beside a musl loader, so the loader files decide only without glibc's.
pub(crate) fn host_is_musl() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    if cfg!(target_env = "musl") {
        return true;
    }
    let has = |dir: &str, prefix: &str| {
        std::fs::read_dir(dir).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
        })
    };
    has("/lib", "ld-musl-")
        && !["/lib", "/lib64", "/usr/lib", "/usr/lib64"]
            .iter()
            .any(|dir| has(dir, "ld-linux") || has(dir, "ld64.so"))
}

/// The SDK platform packages that can hold this host's CLI, preferred first.
pub(crate) fn platform_packages() -> Vec<String> {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    let package = |target: &str| format!("claude-agent-sdk-{target}");
    match std::env::consts::OS {
        "linux" if host_is_musl() => vec![
            package(&format!("linux-{arch}-musl")),
            package(&format!("linux-{arch}")),
        ],
        "linux" => vec![
            package(&format!("linux-{arch}")),
            package(&format!("linux-{arch}-musl")),
        ],
        "macos" => vec![package(&format!("darwin-{arch}"))],
        "windows" => vec![package(&format!("win32-{arch}"))],
        os => vec![package(&format!("{os}-{arch}"))],
    }
}

/// The `node_modules` directories Node searches from the adapter's package.
fn module_dirs(prefix: &Path) -> [PathBuf; 3] {
    let modules = prefix.join("node_modules");
    let nested = modules
        .join("@agentclientprotocol")
        .join("claude-agent-acp")
        .join("node_modules");
    let in_sdk = modules
        .join("@anthropic-ai")
        .join("claude-agent-sdk")
        .join("node_modules");
    [nested, in_sdk, modules]
}

/// The Claude CLI of the npm install under `prefix`, found as the adapter
/// finds it. A file outside `prefix` does not count.
pub(crate) fn npm_cli(prefix: &Path) -> Option<PathBuf> {
    let root = std::fs::canonicalize(prefix).ok()?;
    platform_packages().iter().find_map(|package| {
        module_dirs(prefix).iter().find_map(|modules| {
            let cli = modules.join("@anthropic-ai").join(package).join(CLI_FILE);
            let inside = std::fs::canonicalize(&cli).is_ok_and(|real| real.starts_with(&root));
            (inside && is_executable(&cli)).then_some(cli)
        })
    })
}

/// Whether the npm install under `prefix` expects a platform CLI. Adapters
/// from before the native CLI shipped a script instead.
pub(crate) fn npm_expects_cli(prefix: &Path) -> bool {
    module_dirs(prefix).iter().any(|modules| {
        let manifest = modules
            .join("@anthropic-ai")
            .join("claude-agent-sdk")
            .join("package.json");
        std::fs::read_to_string(manifest)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|value| {
                Some(
                    value
                        .get("optionalDependencies")?
                        .as_object()?
                        .keys()
                        .any(|name| name.starts_with("@anthropic-ai/claude-agent-sdk-")),
                )
            })
            .unwrap_or(false)
    })
}

/// Whether `command` names the standalone adapter executable.
pub(crate) fn is_standalone_command(command: &str) -> bool {
    let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
    name.eq_ignore_ascii_case("claude-agent-acp")
        || name.eq_ignore_ascii_case("claude-agent-acp.exe")
}

/// The record of the standalone install that holds `command`.
pub(crate) fn standalone_record(command: &Path) -> Option<StandaloneRecord> {
    let name = command.file_name()?.to_str()?;
    if command
        .parent()
        .is_none_or(|dir| dir.as_os_str().is_empty())
        || !is_standalone_command(name)
    {
        return None;
    }
    let text = std::fs::read_to_string(command.parent()?.join(STANDALONE_RECORD)).ok()?;
    let record: StandaloneRecord = serde_json::from_str(&text).ok()?;
    (record.command == name && !record.sha256.is_empty()).then_some(record)
}

/// The executable of the standalone install in `dir`.
fn standalone_in(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join(STANDALONE_RECORD)).ok()?;
    let record: StandaloneRecord = serde_json::from_str(&text).ok()?;
    let command = dir.join(&record.command);
    // A record names a file of its own directory and nothing else.
    if command.parent() != Some(dir) {
        return None;
    }
    standalone_record(&command)?;
    is_executable(&command).then_some(command)
}

pub(super) fn has_standalone(install_root: &Path) -> bool {
    standalone_in(&agent_dir(install_root)).is_some()
}

/// Whether `config` starts the verified standalone executable of this host,
/// with no arguments of its own.
pub(super) fn is_managed_standalone(install_root: &Path, config: &AgentConfig) -> bool {
    if !config.args.is_empty() || !is_standalone_command(&config.command) {
        return false;
    }
    let dir = agent_dir(install_root);
    let Some(expected) = standalone_in(&dir) else {
        return false;
    };
    let canonical = |path: &Path| std::fs::canonicalize(path).ok();
    match (
        canonical(&dir),
        canonical(&expected),
        canonical(Path::new(&config.command)),
    ) {
        (Some(dir), Some(expected), Some(actual)) => {
            expected.starts_with(&dir) && expected == actual
        }
        _ => false,
    }
}

/// The Claude CLI that came with the managed install.
pub(super) fn bundled_cli(install_root: &Path) -> Option<PathBuf> {
    let dir = agent_dir(install_root);
    if has_standalone(install_root) {
        let cli = dir.join(CLI_FILE);
        return is_executable(&cli).then_some(cli);
    }
    npm_cli(&dir)
}

/// The CLI for login, logout and probes: the one `CLAUDE_CODE_EXECUTABLE`
/// names, as the adapter uses it, then the bundled one, then `claude` on PATH.
pub(super) fn resolve_cli(
    named: Option<&str>,
    install_root: Option<&Path>,
    path: &str,
) -> Option<PathBuf> {
    if let Some(named) = named.filter(|named| !named.trim().is_empty()) {
        let found = if named.contains('/') || (cfg!(windows) && named.contains('\\')) {
            let named = PathBuf::from(named);
            is_executable(&named).then_some(named)
        } else {
            resolve_runtime_executable(named, path)
        };
        if found.is_none() {
            log::warn!("[acp-claude] CLAUDE_CODE_EXECUTABLE names no executable file");
        }
        return found;
    }
    install_root
        .and_then(bundled_cli)
        .or_else(|| resolve_runtime_executable("claude", path))
}

#[cfg(test)]
#[path = "bundled_tests.rs"]
pub(crate) mod tests;
