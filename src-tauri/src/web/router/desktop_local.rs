//! Desktop local `AppState` constructor (`DesktopLocalParts` + `AppState::desktop_local`).

use std::sync::Arc;

use crate::acp::{AcpCatalogService, AcpInstallService, AcpManager};
use crate::pty::PtyManager;
use crate::web::connection_runtime::ConnectionRuntime;
use crate::web::project_registry::ProjectRegistry;
use crate::web::sink::WsRelaySink;
use crate::web::store::WebStore;
use crate::web::ws::{AppState, HistoryMode};

/// The desktop host pieces a local (in-process) relay connection needs: what
/// `lib.rs` already built for the Tauri app, shared with every carrier.
pub struct DesktopLocalParts {
    pub acp: Arc<AcpManager>,
    pub pty: Arc<PtyManager>,
    pub relay: Arc<WsRelaySink>,
    pub registry: Arc<ProjectRegistry>,
    pub acp_catalog: Option<Arc<AcpCatalogService>>,
    pub acp_install: Option<Arc<AcpInstallService>>,
    pub store: Arc<WebStore>,
    /// Desktop application state dir holding the remote host identity/device registry.
    pub remote_auth_dir: Option<std::path::PathBuf>,
}

impl AppState {
    /// The state behind the desktop's own Tauri `ipc::Channel` carrier.
    ///
    /// Unlike the shared-live host (token gate, every write denied because a
    /// tunnel forwards public traffic from loopback), the caller here is the
    /// app's own webview across the process boundary: no token gate
    /// (`web_auth: None`), writes allowed for the loopback peer
    /// (`shared_live_writes_denied: false`, `allow_remote_writes: false`).
    /// Never serve this state from a network listener. It owns a fresh
    /// [`ConnectionRuntime`] so the exit path can drain its connections.
    #[must_use]
    pub fn desktop_local(parts: DesktopLocalParts) -> Self {
        let history_mode = if parts.relay.persistence().is_some() {
            HistoryMode::Server
        } else {
            HistoryMode::LiveOnly
        };
        Self {
            terminal_events: parts.pty.terminal_events(),
            cwd_tracker: parts.pty.cwd_tracker(),
            git_tracker: parts.pty.git_tracker(),
            exit_code_tracker: parts.pty.exit_code_tracker(),
            acp: parts.acp,
            pty: parts.pty,
            relay: parts.relay,
            registry: parts.registry,
            history_mode,
            acp_catalog: parts.acp_catalog,
            acp_install: parts.acp_install,
            store: Some(parts.store),
            allow_remote_writes: false,
            shared_live_writes_denied: false,
            pending_oauth_flows: Arc::new(parking_lot::RwLock::new(
                std::collections::HashMap::new(),
            )),
            oauth_base_url: "http://127.0.0.1".to_string(),
            web_auth: None,
            // The desktop's in-process channel state never carries the
            // standalone server's reconfigure context (gh-1105).
            server_admin: None,
            connections: parts.remote_auth_dir.map_or_else(ConnectionRuntime::default, |dir| {
                ConnectionRuntime::default().with_remote_auth_dir(dir)
            }),
        }
    }
}
