//! The external OpenCode binary, for launches that need a fresh path.

use super::AcpInstallService;
use crate::acp::opencode_version::ExternalOpenCode;

impl AcpInstallService {
    pub(crate) async fn external_opencode(&self) -> Option<ExternalOpenCode> {
        self.catalog.cached_external_opencode().await
    }

    /// `None` when no fresh probe result is cached.
    pub(crate) fn known_external_opencode(&self) -> Option<Option<ExternalOpenCode>> {
        self.catalog.known_external_opencode()
    }
}
