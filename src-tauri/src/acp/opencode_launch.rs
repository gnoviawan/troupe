//! Which OpenCode binary a launch uses.
//!
//! A saved or recorded launch config holds an absolute path. An update can
//! move the managed binary (older installs used `package/bin/opencode`), and
//! a 2.x install can replace a 1.x one. [`refresh`] points such a config at
//! the binary the catalog offers now. A path outside Troupe's install folder
//! may be the user's own choice, so it stays unless it is gone.

use std::path::{Component, Path};
use std::sync::{Arc, OnceLock};

use crate::acp::agent_aliases::{canonical_agent_id, config_ids, legacy_ids_for, pick};
use crate::acp::config::AgentConfig;
use crate::acp::install::{AcpInstallService, InstalledAgent};
use crate::acp::opencode_version::{is_before_v2, ExternalOpenCode};

pub(crate) const OPENCODE: &str = "opencode";
/// The folder name of every host's install root.
const INSTALL_ROOT: &str = "acp-registry-binaries";

static HOST_INSTALLS: OnceLock<Arc<AcpInstallService>> = OnceLock::new();

/// Let every spawn of this process refresh its path from `installs`.
pub(crate) fn attach(installs: Arc<AcpInstallService>) {
    if HOST_INSTALLS.set(installs).is_err() {
        log::warn!("[acp-opencode] install service already attached; kept the first");
    }
}

/// Whether `config_id` is the config id of the registry's OpenCode.
pub(crate) fn is_opencode_config(config_id: &str) -> bool {
    config_id
        .strip_prefix("acp-registry:")
        .is_some_and(|id| canonical_agent_id(id) == OPENCODE)
}

fn is_opencode(config: &AgentConfig) -> bool {
    config
        .config_id
        .as_deref()
        .is_some_and(|id| is_opencode_config(id.trim()))
}

/// The install record that serves the catalog agent `id`: its own, else a
/// legacy one. For OpenCode a 2.x record wins over a 1.x one.
pub(crate) fn preferred_install<'a>(
    installed: &'a [InstalledAgent],
    id: &str,
) -> Option<&'a InstalledAgent> {
    let canonical = canonical_agent_id(id);
    let mut legacy = legacy_ids_for(canonical);
    legacy.sort_unstable();
    let records: Vec<&InstalledAgent> = std::iter::once(canonical)
        .chain(legacy)
        .filter_map(|id| installed.iter().find(|record| record.agent_id == id))
        .collect();
    if canonical == OPENCODE {
        if let Some(current) = records.iter().find(|r| !is_before_v2(&r.version)) {
            return Some(current);
        }
    }
    records.first().copied()
}

/// The saved config of `config_id`'s agent.
pub(crate) fn saved_config<'a>(
    saved: &'a [AgentConfig],
    config_id: &str,
) -> Option<&'a AgentConfig> {
    pick(saved, config_id, |config| {
        config.config_id.as_deref().unwrap_or_default()
    })
}

/// Give a recorded config the command and args of the saved one, which an
/// update or the user may have changed since the last start.
pub(crate) fn follow_saved(config: &mut AgentConfig, saved: &AgentConfig) {
    if !is_opencode(config) || !is_opencode(saved) {
        return;
    }
    if config.command == saved.command && config.args == saved.args {
        return;
    }
    log::info!("[acp-opencode] a recorded launch takes the saved config's command");
    config.command.clone_from(&saved.command);
    config.args.clone_from(&saved.args);
}

/// [`follow_saved`] for a launch the host remembers in memory.
pub(crate) fn follow_host_saved(mut config: AgentConfig) -> AgentConfig {
    if is_opencode(&config) {
        let saved = crate::acp::orchestrator::stored_agent_configs().unwrap_or_default();
        let id = config.config_id.clone().unwrap_or_default();
        if let Some(saved) = saved_config(&saved, id.trim()) {
            follow_saved(&mut config, saved);
        }
    }
    config
}

fn is_install_folder(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| canonical_agent_id(name) == OPENCODE)
}

/// Whether `path` lies in an OpenCode folder of an install root: `root`, or
/// any folder named like one, since a data folder can move.
fn is_managed(path: &Path, root: &Path) -> bool {
    if path.components().any(|part| part == Component::ParentDir) {
        return false;
    }
    let ids = config_ids(&format!("acp-registry:{OPENCODE}"));
    let under_root = ids.iter().any(|id| {
        let folder = id.trim_start_matches("acp-registry:");
        path.starts_with(root.join(folder))
    });
    under_root
        || path.ancestors().skip(1).any(|dir| {
            dir.file_name().is_some_and(is_install_folder)
                && dir
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|name| name == INSTALL_ROOT)
        })
}

fn is_gone(path: &Path) -> bool {
    let missing = |path: &Path| matches!(path.try_exists(), Ok(false));
    if !missing(path) {
        return false;
    }
    // Windows starts `C:\bin\opencode` from `opencode.exe`.
    !cfg!(windows)
        || ["exe", "cmd", "bat"].iter().all(|extension| {
            let mut full = path.as_os_str().to_owned();
            full.push(".");
            full.push(extension);
            missing(Path::new(&full))
        })
}

/// What a stale config needs.
#[derive(Debug, PartialEq, Eq)]
enum Need {
    Nothing,
    Replace(InstalledLaunch),
    /// Only an external 2.x binary, or else the 1.x install, can serve.
    External(Option<InstalledLaunch>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InstalledLaunch {
    command: String,
    args: Vec<String>,
}

fn need(config: &AgentConfig, root: &Path, installed: &[InstalledAgent]) -> Need {
    let path = Path::new(&config.command);
    if !is_opencode(config) || !path.is_absolute() {
        return Need::Nothing;
    }
    let record = preferred_install(installed, OPENCODE).filter(|record| {
        let target = Path::new(&record.command);
        target.is_absolute() && target.is_file()
    });
    let launch = |record: &InstalledAgent| InstalledLaunch {
        command: record.command.clone(),
        args: record.args.clone(),
    };
    let managed = is_managed(path, root);
    match record {
        Some(record) if !is_before_v2(&record.version) => {
            let same = Path::new(&record.command) == path;
            if !same && (managed || is_gone(path)) {
                Need::Replace(launch(record))
            } else {
                Need::Nothing
            }
        }
        _ if managed || is_gone(path) => Need::External(record.map(launch)),
        _ => Need::Nothing,
    }
}

fn replace(config: &mut AgentConfig, launch: InstalledLaunch) {
    if Path::new(&config.command) == Path::new(&launch.command) {
        return;
    }
    log::info!("[acp-opencode] replaced a stale launch path with the current install");
    config.command = launch.command;
    // Args the user added stay.
    if config.args.is_empty() || config.args == ["acp"] {
        config.args = launch.args;
    }
}

fn external_launch(found: ExternalOpenCode) -> InstalledLaunch {
    InstalledLaunch {
        command: found.path.to_string_lossy().into_owned(),
        args: vec!["acp".to_string()],
    }
}

/// [`refresh`] without a probe, for callers that cannot wait. The spawn
/// finishes the work.
pub(crate) fn refresh_now(config: &mut AgentConfig, installs: &AcpInstallService) {
    if !is_opencode(config) {
        return;
    }
    match need(config, installs.root(), &installs.installed_agents()) {
        Need::Nothing => {}
        Need::Replace(launch) => replace(config, launch),
        Need::External(fallback) => {
            // Unknown until a probe ran: the spawn decides.
            let Some(found) = installs.known_external_opencode() else {
                return;
            };
            let found = found.filter(|found| !is_gone(&found.path));
            if let Some(launch) = found.map(external_launch).or(fallback) {
                replace(config, launch);
            }
        }
    }
}

/// Point a stale OpenCode config at the binary the catalog offers now.
pub(crate) async fn refresh(config: &mut AgentConfig, installs: &AcpInstallService) {
    if !is_opencode(config) {
        return;
    }
    match need(config, installs.root(), &installs.installed_agents()) {
        Need::Nothing => {}
        Need::Replace(launch) => replace(config, launch),
        Need::External(fallback) => {
            let found = installs.external_opencode().await;
            let found = found.filter(|found| !is_gone(&found.path));
            match found.map(external_launch).or(fallback) {
                Some(launch) => replace(config, launch),
                None if is_gone(Path::new(&config.command)) => {
                    log::warn!(
                        "[acp-opencode] the launch path is gone and no other OpenCode was found"
                    );
                }
                None => {}
            }
        }
    }
}

/// [`refresh`] with this process's install service.
pub(crate) async fn refresh_for_spawn(config: &mut AgentConfig) {
    if let Some(installs) = HOST_INSTALLS.get() {
        refresh(config, installs).await;
    }
}

#[cfg(test)]
#[path = "opencode_launch_tests.rs"]
mod tests;
