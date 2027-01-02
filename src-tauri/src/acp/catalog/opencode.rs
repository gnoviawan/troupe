//! The OpenCode row of the catalog when the user has their own binary.

use std::time::Instant;

use super::{
    AcpCatalog, AcpCatalogService, CatalogAgent, InstalledCatalogInfo, SupportedAcpAgentStatus,
    PROBE_TTL,
};
use crate::acp::opencode_launch::OPENCODE;
use crate::acp::opencode_version::{is_before_v2, ExternalOpenCode};

/// Whether an external 2.x binary may fill the row: Troupe has no install,
/// or only a 1.x one.
fn takes_external(agent: &CatalogAgent) -> bool {
    agent.id == OPENCODE
        && agent
            .installed
            .as_ref()
            .is_none_or(|installed| installed.version.as_deref().is_some_and(is_before_v2))
}

impl AcpCatalogService {
    /// When OpenCode has no Troupe-managed 2.x install, attach a v2 binary
    /// found on PATH or under `~/.opencode/bin`. A managed 2.x install
    /// already in `installed` wins and this probe does not run.
    pub async fn apply_external_opencode(&self, catalog: &mut AcpCatalog) {
        if !catalog.agents.iter().any(takes_external) {
            return;
        }
        let binary = self.cached_external_opencode().await;
        apply_external_opencode_binary(catalog, binary.as_ref());
    }

    /// The fresh cached probe result, if there is one.
    pub(crate) fn known_external_opencode(&self) -> Option<Option<ExternalOpenCode>> {
        let guard = self.opencode_probe.lock();
        let (probed_at, cached) = guard.as_ref()?;
        (probed_at.elapsed() < PROBE_TTL).then(|| cached.clone())
    }

    pub(crate) async fn cached_external_opencode(&self) -> Option<ExternalOpenCode> {
        if let Some(cached) = self.known_external_opencode() {
            return cached;
        }
        let probed = match tokio::task::spawn_blocking(
            crate::acp::opencode_version::probe_external_opencode_v2,
        )
        .await
        {
            Ok(found) => found,
            Err(_) => {
                log::warn!("[acp-catalog] opencode probe task failed");
                tracing::warn!("[acp-catalog] opencode probe task failed");
                None
            }
        };
        *self.opencode_probe.lock() = Some((Instant::now(), probed.clone()));
        probed
    }

    #[cfg(test)]
    pub(crate) fn set_external_opencode_for_test(&self, found: Option<ExternalOpenCode>) {
        *self.opencode_probe.lock() = Some((Instant::now(), found));
    }
}

/// Fill the OpenCode catalog row from an external v2 binary.
///
/// A managed 2.x install is left alone, and `binary == None` changes
/// nothing. `version` stays empty: clients, older ones too, compare it with
/// the registry and would offer an update that replaces the user's binary.
pub(crate) fn apply_external_opencode_binary(
    catalog: &mut AcpCatalog,
    binary: Option<&ExternalOpenCode>,
) {
    let Some(binary) = binary else {
        return;
    };
    let Some(agent) = catalog
        .agents
        .iter_mut()
        .find(|agent| takes_external(agent))
    else {
        return;
    };
    if agent.installed.is_some() {
        log::info!("[acp-opencode] the external 2.x binary replaces the managed 1.x install");
    }
    agent.status = SupportedAcpAgentStatus::Ready;
    agent.installed = Some(InstalledCatalogInfo {
        command: binary.path.to_string_lossy().into_owned(),
        args: vec!["acp".to_string()],
        version: None,
        external: true,
        external_version: Some(binary.version.clone()),
    });
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;
