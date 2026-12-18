use super::{HostAcpCatalogStore, HostAcpInstallStore, IpcResult};
use crate::pty::PtyManager;
use crate::remote;
use crate::web::host_policy;
use std::sync::Arc;
use tauri::State;

// ==================== Remote Server Commands ====================

/// Start the desktop-hosted shared-live web server.
///
/// Shares the desktop's live `AcpManager` sessions with a phone/browser client.
///
/// Starts the in-process localhost web server (the same one the standalone
/// `termul-server` binary uses), then brings up a built-in cloudflared
/// quick-tunnel so the phone can reach it on any network — the popover renders
/// the ephemeral `https://*.trycloudflare.com` URL as a QR. The `bind_mode`
/// param is accepted for API stability but ignored (the tunnel targets
/// localhost). The tunnel is always started right after the server binds, so
/// the shared-live host is always token-gated (AD-3): the bearer token is
/// required on HTTP, `/ws` and `/terminal/ws`, and the URL in the status
/// (QR / copy link) carries it in the `#token=` fragment. The desktop's single
/// web store (`shared_live_data`) is reused across stop/start cycles.
///
/// `allow_writes` (default `false`) chooses the remote access level: view-only,
/// or full control (remote clients may prompt agents, run terminals and edit
/// files). It is fixed for the life of the server.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn remote_server_start(
    acp_manager: State<'_, Arc<crate::acp::AcpManager>>,
    pty_manager: State<'_, Arc<PtyManager>>,
    ws_relay: State<'_, Arc<crate::web::WsRelaySink>>,
    remote_state: State<'_, Arc<remote::RemoteServerState>>,
    project_registry: State<'_, Arc<crate::web::ProjectRegistry>>,
    acp_catalog_store: State<'_, HostAcpCatalogStore>,
    acp_install_store: State<'_, HostAcpInstallStore>,
    shared_live_data: State<'_, remote::SharedLiveData>,
    bind_mode: Option<String>,
    allow_writes: Option<bool>,
    tunnel_mode: Option<remote::TunnelMode>,
) -> Result<IpcResult<remote::RemoteStatus>, String> {
    let policy = host_policy::current();
    if let Err(error) = host_policy::ensure_remote_start_allowed(policy) {
        return Ok(IpcResult::error(
            error.to_string(),
            host_policy::REMOTE_POLICY_OFF_CODE,
        ));
    }
    // Omitted → view-only. Full control is an explicit desktop-user opt-in.
    let access = remote::RemoteAccess::from_allow_writes(allow_writes.unwrap_or(false));
    log::info!("remote_server_start: access={}", access.as_str());
    // Default to localhost only when the caller omits the bind mode; an
    // explicit-but-unrecognized value (e.g. a typo of "all") is an error — do
    // not silently downgrade to localhost (the phone would silently fail to
    // connect).
    let bind_mode = match bind_mode.as_deref() {
        None => remote::RemoteBindMode::Localhost,
        Some(s) => remote::RemoteBindMode::parse(s)
            .ok_or_else(|| format!("invalid bind mode '{s}': use 'localhost' or 'all'",))?,
    };
    // CAP-6 / Story 8: thread the desktop's `AcpCatalogService` (opened under
    // `<app_data_dir>/acp-catalog` in `lib.rs`) through to `serve_router` so
    // the web/remote client can resolve the catalog through `GET /acp/catalog`
    // + WS `list_acp_catalog`. `None` degrades to `ACP_CATALOG_UNAVAILABLE`.
    let acp_catalog = acp_catalog_store.store().map(Arc::clone);
    // CAP-6 / Story 9: thread the desktop's `AcpInstallService` (opened under
    // `<app_data_dir>/acp-registry-binaries` in `lib.rs`) through to
    // `serve_router` so the web/remote client can install through
    // `POST /acp/install` + WS `install_acp_agent`. `None` degrades to
    // `ACP_INSTALL_UNAVAILABLE`.
    let acp_install = acp_install_store.store().map(Arc::clone);
    // A supplied mode replaces the persisted selection before the server is
    // started; no supply means the saved selection (or Quick on first run).
    let tunnel_mode = match tunnel_mode {
        Some(remote::TunnelMode::Managed { .. }) => {
            match remote::TunnelMode::use_connect(&shared_live_data.data_dir) {
                Ok(mode) => {
                    log::info!("remote_server_start: tunnel switched to the Troupe Connect address");
                    mode
                }
                Err(e) => {
                    log::warn!("remote_server_start: Troupe Connect address refused: {e}");
                    return Ok(IpcResult::error(e.to_string(), "REMOTE_TUNNEL_CONFIG_INVALID"));
                }
            }
        }
        Some(mode) => {
            if let Err(e) = mode.save(&shared_live_data.data_dir) {
                return Ok(IpcResult::error(e.to_string(), "REMOTE_TUNNEL_CONFIG_INVALID"));
            }
            mode
        }
        None => match remote::tunnel_config::TunnelMode::load(&shared_live_data.data_dir) {
            Ok(mode) => mode,
            Err(e) => {
                return Ok(IpcResult::error(e.to_string(), "REMOTE_TUNNEL_CONFIG_INVALID"));
            }
        },
    };
    let started = remote_state
        .start_with_access(
            acp_manager.inner().clone(),
            pty_manager.inner().clone(),
            ws_relay.inner().clone(),
            project_registry.inner().clone(),
            bind_mode,
            // The cloudflared tunnel starts right after the bind below, so the
            // host must be token-gated from the first request.
            true,
            crate::browser_automation::browser_host().is_some()
                || crate::comu::comu_host().is_some(),
            shared_live_data.inner(),
            acp_catalog,
            acp_install,
            access,
        )
        .await;
    match started {
        Ok(status) => {
            // Server is up on localhost. Bring up the cloudflared quick-tunnel so
            // the phone can reach it on any network — the QR encodes the resulting
            // ephemeral HTTPS URL (edge TLS via cloudflared) plus the bearer token.
            // On tunnel failure, drain the server and surface the error so the
            // popover never holds a localhost-only server + a stale toggle.
            let port = match status.port {
                Some(p) => p,
                None => {
                    return Ok(IpcResult::error(
                        "started remote server reported no port".to_string(),
                        "REMOTE_START_FAILED",
                    ))
                }
            };
            // The listener stays up for the Troupe Connect relay; only the
            // public address is withheld.
            if remote::tunnel_config::public_address_blocked(&shared_live_data.data_dir) {
                log::info!("remote_server_start: End-to-end encrypted only is on; no public tunnel");
                return Ok(IpcResult::success(remote_state.status()));
            }
            match remote::cloudflared::start_configured_tunnel(&tunnel_mode, port).await {
                Ok(tunnel) => {
                    // Clone the URL before attach consumes it, so the background
                    // probe can log reachability without blocking the QR.
                    let probe_url = tunnel.url.clone();
                    let uses_cloudflared = tunnel.uses_cloudflared;
                    if let Err(e) = remote_state.attach_tunnel(tunnel.url, tunnel.child) {
                        // attach killed the child. End-to-end encrypted only was
                        // switched on meanwhile: keep the relay listener, as the
                        // check above does. Otherwise the server stopped between
                        // start and attach; make sure it is down.
                        if e == remote::tunnel_config::E2EE_ONLY_NO_PUBLIC_ADDRESS {
                            return Ok(IpcResult::success(remote_state.status()));
                        }
                        let _ = remote_state.stop().await;
                        return Ok(IpcResult::error(e, "REMOTE_TUNNEL_FAILED"));
                    }
                    // Best-effort reachability probe in the background — logs
                    // whether the edge routes to the origin. Non-blocking so the
                    // QR appears immediately; never hides the QR on probe timeout
                    // (a slow edge / cold start must not block the connect UI).
                    if uses_cloudflared {
                        tokio::spawn(remote::cloudflared::log_tunnel_reachability(probe_url));
                    }
                    Ok(IpcResult::success(remote_state.status()))
                }
                Err(e) => {
                    let _ = remote_state.stop().await;
                    Ok(IpcResult::error(e, "REMOTE_TUNNEL_FAILED"))
                }
            }
        }
        Err(e) => Ok(IpcResult::error(e, "REMOTE_START_FAILED")),
    }
}

/// Stop the desktop-hosted web server.
///
/// Signals graceful shutdown to the serve task. The desktop's live agents are
/// NOT killed — they survive a shared-live toggle-off. The durable project
/// registry is NOT cleared: it belongs to the desktop, not to the server, and
/// keeps serving the project list while shared-live is off.
#[tauri::command]
pub async fn remote_server_stop(
    remote_state: State<'_, Arc<remote::RemoteServerState>>,
) -> Result<IpcResult<remote::RemoteStatus>, String> {
    match remote_state.stop().await {
        Ok(status) => Ok(IpcResult::success(status)),
        Err(e) => Ok(IpcResult::error(e, "REMOTE_STOP_FAILED")),
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatusWithTunnel {
    #[serde(flatten)]
    status: remote::RemoteStatus,
    tunnel_mode: Option<remote::TunnelMode>,
    tunnel_config_error: Option<String>,
    connect_tunnel: remote::tunnel_config::ConnectTunnelChoice,
}

/// Get the desktop-hosted web server status and saved tunnel selection.
#[tauri::command]
pub async fn remote_server_status(
    shared_live_data: State<'_, remote::SharedLiveData>,
    remote_state: State<'_, Arc<remote::RemoteServerState>>,
) -> Result<IpcResult<RemoteStatusWithTunnel>, String> {
    let mode = remote::TunnelMode::load(&shared_live_data.data_dir);
    Ok(IpcResult::success(RemoteStatusWithTunnel {
        status: remote_state.status(),
        tunnel_config_error: mode.as_ref().err().map(|error| error.to_string()),
        tunnel_mode: mode.ok(),
        connect_tunnel: remote::tunnel_config::ConnectTunnelChoice::load(&shared_live_data.data_dir),
    }))
}

/// Payload of [`project_registry_import`].
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRegistryImportPayload {
    pub projects: Vec<crate::web::ProjectSummary>,
    #[serde(default)]
    pub default_project_id: Option<String>,
}

/// One-shot import of the renderer's old project list into the durable
/// registry (first launch after the upgrade). Allowed only while the registry
/// file says nothing was imported: ids not yet registered are added, existing
/// ids are kept (never overwritten), the default applies only when none is
/// set, and the registry is marked imported — durably, even for an empty list.
/// A repeat is an ok no-op replying `{ imported: false }`. The renderer deletes
/// its own `projects` key only after this acknowledges.
#[tauri::command]
pub async fn project_registry_import(
    payload: ProjectRegistryImportPayload,
    project_registry: State<'_, Arc<crate::web::ProjectRegistry>>,
    ws_relay: State<'_, Arc<crate::web::WsRelaySink>>,
) -> Result<IpcResult<crate::web::project_registry::ImportOutcome>, String> {
    match crate::web::project_registry::import_projects(
        project_registry.inner(),
        ws_relay.inner(),
        payload.projects,
        payload.default_project_id,
    ) {
        Ok(outcome) => Ok(IpcResult::success(outcome)),
        Err(error) => {
            log::error!("project_registry_import: {error}");
            Ok(IpcResult::error(error.message(), error.http_code()))
        }
    }
}

/// Compatibility refresh command for older renderer callers.
///
/// Durable desktop history is owned by `acp_history_*`; this command retains
/// the old invoke shape but only tells `chat_history` watchers the index changed.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct SyncChatHistoryPayload {
    /// The full session index (wire `PersistedSessionSummary[]` shape).
    /// `None` on a payload-only sync (the `useAcpHistorySync` hook owns the
    /// index push; `persistSession` pushes only its payload to avoid a
    /// double `set_index` + double broadcast per mutation).
    #[serde(default)]
    pub index: Option<Vec<crate::acp::SessionIndexEntry>>,
    /// Monotonic revision stamped by the renderer on each index push
    /// (`useAcpHistorySync` increments it; the seed in `RemoteAccessPopover`
    /// omits it → `0`). `set_index` rejects a push whose revision is strictly
    /// lower than the current one so a delayed older index cannot replace a
    /// newer snapshot. Absent on a payload-only sync (unused).
    #[serde(default)]
    pub revision: Option<u64>,
    /// Optional per-session payloads (`{ metadata, messages }`) — pushed lazily
    /// (only sessions the renderer has in memory). Omitted on an index-only sync.
    #[serde(default)]
    pub payloads: Option<std::collections::HashMap<String, serde_json::Value>>,
}

#[tauri::command]
pub async fn remote_sync_chat_history(
    payload: SyncChatHistoryPayload,
    ws_relay: State<'_, Arc<crate::web::WsRelaySink>>,
    remote_state: State<'_, Arc<remote::RemoteServerState>>,
) -> Result<IpcResult<()>, String> {
    // Defense in depth: the TS caller already gates on `running`, but the
    // server may have just been stopped (`remote_server_stop` clears the
    // cache). Early-return so a late push does not repopulate a cache that
    // was just cleared.
    if !remote_state.status().running {
        return Ok(IpcResult::success(()));
    }
    // Compatibility bridge only: durable desktop history is now written by
    // the dedicated `acp_history_*` commands. Existing callers may still use
    // this command to request a browser index refresh, but payload/index values
    // are deliberately not retained or cloned in Rust memory.
    let _ = payload;
    crate::web::watch::publish_chat_history(ws_relay.inner(), &[]);
    Ok(IpcResult::success(()))
}
