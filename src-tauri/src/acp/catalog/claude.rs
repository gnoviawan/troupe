//! How the host gets Claude Agent ACP: the npm package when Node.js 22+ and
//! npm are there, else the registry's standalone executable.

use serde_json::{Map, Value};

use super::{AcpCatalog, CatalogRuntimeAvailability, SupportedAcpAgentStatus};
use crate::acp::archive::{download_kind, normalize_cmd_path, DownloadKind};
use crate::acp::claude_agent::bundled::{host_is_musl, is_standalone_command};
use crate::acp::claude_agent::{claude_runtime_block, claude_status, claude_unavailable_reason};

/// A standalone build the host can install and verify.
pub(crate) struct StandaloneTarget<'a> {
    pub(crate) key: String,
    pub(crate) target: &'a Map<String, Value>,
    pub(crate) command: String,
    pub(crate) sha256: String,
}

/// The standalone build for `platform_arch`. Only an archive with a sha256
/// and the adapter executable at its top, started without arguments, counts.
pub(crate) fn standalone_target<'a>(
    distribution: &'a Value,
    platform_arch: &str,
) -> Option<StandaloneTarget<'a>> {
    let binaries = distribution.get("binary")?.as_object()?;
    let musl = format!("{platform_arch}-musl");
    let key = if host_is_musl() && binaries.contains_key(&musl) {
        musl
    } else {
        platform_arch.to_string()
    };
    let target = binaries.get(&key)?.as_object()?;
    let text = |name: &str| target.get(name).and_then(Value::as_str);
    let (cmd, archive, sha256) = (text("cmd")?, text("archive")?, text("sha256")?);
    let command = normalize_cmd_path(cmd).to_str()?.to_string();
    let no_args = target
        .get("args")
        .is_none_or(|args| args.as_array().is_some_and(Vec::is_empty));
    let usable = download_kind(archive, cmd) == Some(DownloadKind::Archive)
        && sha256.len() == 64
        && sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        && !command.contains(['/', '\\'])
        && is_standalone_command(&command)
        && no_args;
    usable.then(|| StandaloneTarget {
        key,
        target,
        command,
        sha256: sha256.to_ascii_lowercase(),
    })
}

/// Runtime requirements and status of a Claude entry that is not installed.
pub(super) fn resolve(
    runtimes: &CatalogRuntimeAvailability,
    distribution: &Value,
    platform_arch: &str,
) -> (Vec<String>, SupportedAcpAgentStatus) {
    let (status, _) = claude_status(runtimes, SupportedAcpAgentStatus::InstallRequired);
    if status == SupportedAcpAgentStatus::NeedsRuntime
        && standalone_target(distribution, platform_arch).is_some()
    {
        return (Vec::new(), SupportedAcpAgentStatus::InstallRequired);
    }
    (vec!["node".to_string(), "npm".to_string()], status)
}

/// The reason shown for a blocked Claude entry, from its resolved status.
pub(super) fn sync_reason(catalog: &mut AcpCatalog) {
    let Some(agent) = catalog.agents.iter().find(|agent| agent.id == "claude-acp") else {
        return;
    };
    let runtimes = &mut catalog.host.runtimes;
    runtimes.unavailable_reason = claude_runtime_block(runtimes.node_major, runtimes.npm)
        .filter(|_| agent.status == SupportedAcpAgentStatus::NeedsRuntime)
        .map(|block| claude_unavailable_reason(block).to_string());
}

/// Status of an installed Claude entry. The standalone executable needs no
/// runtime; an npm install still needs Node.js and npm.
pub(super) fn installed_status(
    runtimes: &CatalogRuntimeAvailability,
    command: &str,
) -> SupportedAcpAgentStatus {
    if is_standalone_command(command) {
        return SupportedAcpAgentStatus::Ready;
    }
    claude_status(runtimes, SupportedAcpAgentStatus::Ready).0
}

#[cfg(test)]
#[path = "claude_tests.rs"]
mod tests;
