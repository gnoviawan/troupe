//! Reuse a `cursor-agent` or `grok` the user installed, so Troupe need not
//! download its own copy.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::acp::antigravity_cli::{parse_agy_version, read_version_on};
use crate::acp::catalog::{AcpCatalog, InstalledCatalogInfo, SupportedAcpAgentStatus};
use crate::acp::config::{resolve_runtime_executable, runtime_resolution_path};

struct Cli {
    id: &'static str,
    program: &'static str,
    /// Install folders below the home folder.
    folders: &'static [&'static str],
    /// Older versions lack the methods the adapter uses.
    floor: (u64, u64, u64),
    banner: &'static str,
    args: &'static [&'static str],
}

const CLIS: [Cli; 2] = [
    Cli {
        id: "cursor",
        program: "cursor-agent",
        folders: &[".local/bin"],
        floor: (2026, 9, 1),
        banner: "",
        args: &["acp"],
    },
    Cli {
        id: "grok-build",
        program: "grok",
        folders: &[".grok/bin"],
        floor: (1, 0, 0),
        // Other programs are called `grok` too.
        banner: "grok ",
        args: &["agent", "stdio"],
    },
];

type Found = Vec<(&'static str, PathBuf)>;
static FOUND: Mutex<Option<(Instant, Found)>> = Mutex::new(None);
const KEEP: Duration = Duration::from_secs(300);

/// Whether Troupe downloaded this program.
pub(super) fn is_managed(command: &Path, args: &[String]) -> bool {
    let inside = |path: &Path| {
        path.components()
            .any(|c| c.as_os_str() == crate::data_lock::ACP_INSTALL_DIR_NAME)
    };
    inside(command) || args.iter().any(|arg| inside(Path::new(arg)))
}

pub(super) fn usable(id: &str, version: &str) -> bool {
    CLIS.iter().find(|cli| cli.id == id).is_some_and(|cli| {
        version.trim_start().starts_with(cli.banner)
            // The `grok` regex tool prints `grok 1.20171018.1`.
            && parse_agy_version(version).is_some_and(|v| v >= cli.floor && v.1 < 10_000)
    })
}

#[cfg(all(test, unix))]
pub(super) fn find_grok(path: &str, home: Option<&Path>) -> Option<PathBuf> {
    find(&CLIS[1], path, home)
}

fn find(cli: &Cli, path: &str, home: Option<&Path>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = resolve_runtime_executable(cli.program, path)
        .into_iter()
        .collect();
    for folder in cli.folders {
        let Some(dir) = home.map(|home| home.join(folder)) else {
            continue;
        };
        if let Some(found) = resolve_runtime_executable(cli.program, &dir.to_string_lossy()) {
            if !candidates.contains(&found) {
                candidates.push(found);
            }
        }
    }
    candidates
        .into_iter()
        .find(|candidate| match read_version_on(candidate, Some(path)) {
            Ok(version) => usable(cli.id, &version),
            Err(why) => {
                log::warn!(
                    "[acp-vendor] could not read the version of an installed {}: {why}",
                    cli.program
                );
                false
            }
        })
}

fn probe(refresh: bool) -> Found {
    if let Some((at, found)) = FOUND.lock().as_ref() {
        if !refresh && at.elapsed() < KEEP {
            return found.clone();
        }
    }
    let path = runtime_resolution_path();
    let home = crate::acp::quick_chat::home_dir();
    let found: Found = CLIS
        .iter()
        .filter_map(|cli| Some((cli.id, find(cli, &path, home.as_deref())?)))
        .collect();
    for (id, _) in &found {
        log::info!("[acp-vendor] using the {id} CLI installed on this machine");
    }
    *FOUND.lock() = Some((Instant::now(), found.clone()));
    found
}

pub(super) fn apply(catalog: &mut AcpCatalog, found: &[(&str, PathBuf)]) {
    for (id, program) in found {
        let Some(cli) = CLIS.iter().find(|cli| cli.id == *id) else {
            continue;
        };
        let Some(agent) = catalog
            .agents
            .iter_mut()
            .find(|a| a.id == *id && a.installed.is_none())
        else {
            continue;
        };
        agent.status = SupportedAcpAgentStatus::Ready;
        agent.installed = Some(InstalledCatalogInfo {
            command: program.to_string_lossy().into_owned(),
            args: cli.args.iter().map(|arg| arg.to_string()).collect(),
            // These update themselves.
            version: None,
            external: false,
            external_version: None,
        });
    }
}

/// Offer installed CLIs for the rows Troupe has no install of. `refresh`
/// looks for them again.
pub(crate) async fn apply_installed(catalog: &mut AcpCatalog, refresh: bool) {
    if !cfg!(test) {
        super::pi_setup::apply(catalog, refresh).await;
    }
    let wanted = catalog
        .agents
        .iter()
        .any(|a| a.installed.is_none() && CLIS.iter().any(|cli| cli.id == a.id));
    // Tests must not depend on what this machine has installed.
    if !wanted || cfg!(test) {
        return;
    }
    match tokio::task::spawn_blocking(move || probe(refresh)).await {
        Ok(found) => apply(catalog, &found),
        Err(_) => log::warn!("[acp-vendor] the search for installed CLIs failed"),
    }
}
