//! Desktop-hosted shared-live ACP web server — in-process lifecycle.
//!
//! Replaces the legacy PTY bridge (`remote/server.rs`, removed). Where the old
//! server proxied live PTY I/O over a separate WebSocket, this wraps the same
//! [`crate::web`] Axum server the standalone `termul-server` binary uses, so the
//! desktop's live `AcpManager` (the same agent sessions the renderer sees) is
//! shared with a browser/phone client over the LAN — the "shared-live" mode.
//!
//! ## Lifecycle
//!
//! `RemoteServerState` is a `Mutex<Option<RemoteServer>>` managed by Tauri. The
//! status-bar control drives `remote_server_start` / `_stop` (see `commands.rs`),
//! which delegate to [`RemoteServerState::start`] / [`stop`].
//!
//! ## The kill-all hazard
//!
//! The standalone `web::serve` calls `AcpManager::kill_all` after Axum drains —
//! correct for a binary that owns its agents, but catastrophic for the desktop,
//! where stopping the shared-live server must NOT kill the desktop's live agents.
//! This path therefore calls [`crate::web::serve_router`] directly (which never
//! kills agents) and drives shutdown through an `oneshot` channel.
//!
//! ## Bind model and the bearer token (AD-3)
//!
//! Defaults to localhost. `All` (`0.0.0.0`) exposes the server on the LAN. The
//! host is ungated ONLY on loopback with no tunnel: when it binds beyond
//! loopback or the caller advertises a tunnel URL, the bearer token is
//! required on HTTP, `/ws` and `/terminal/ws` (see
//! [`shared_live_requires_token`]). The token is persisted under the desktop's
//! `app_data_dir` and rides the shared URL's `#token=` fragment, so a scanning
//! device connects without a manual entry.
//!
//! ## Remote access level
//!
//! Remote clients are view-only by default. The desktop user can start
//! sharing with [`RemoteAccess::FullControl`], which lifts the shared-live
//! write denial and always requires the bearer token.
//!
//! ## One host per durable path (AD-14)
//!
//! The shared-live host never opens a store of its own and never touches the
//! service-account state dir: the caller hands in the desktop's single
//! already-opened, already-locked `Arc<WebStore>` ([`SharedLiveData`]), so
//! stop/start cycles reuse the same instance.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tokio::process::Child;
use tokio::sync::oneshot;
use tracing::{info, warn};

use crate::acp::{AcpCatalogService, AcpInstallService, AcpManager};
use crate::pty::PtyManager;
use crate::web::auth::{self, WebAuth, WebAuthOrigin, WebAuthResolution};
use crate::web::host_allow::HostAllowList;
use crate::web::host_policy;
use crate::web::sink::WsRelaySink;
use crate::web::store::WebStore;
use crate::web::{serve_router, ProjectRegistry, ServerConfig};

/// Which network interface(s) the in-process web server binds to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteBindMode {
    /// `127.0.0.1` — localhost only (default, safest).
    Localhost,
    /// `0.0.0.0` — all interfaces (LAN / other devices on the network).
    All,
}

impl RemoteBindMode {
    /// Parse a host string into a bind mode.
    ///
    /// Accepts `localhost` / `127.0.0.1` / `loopback` → [`Localhost`], and
    /// `all` / `0.0.0.0` / `any` → [`All`]. Anything else returns `None`.
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "localhost" | "127.0.0.1" | "loopback" => Some(Self::Localhost),
            "all" | "0.0.0.0" | "any" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Localhost => "localhost",
            Self::All => "all",
        }
    }

    /// Bind host string for [`ServerConfig`] (`127.0.0.1` or `0.0.0.0`).
    pub fn host(self) -> &'static str {
        match self {
            Self::Localhost => "127.0.0.1",
            Self::All => "0.0.0.0",
        }
    }

    /// Human-readable bind target for the UI.
    pub fn display_host(self) -> &'static str {
        self.host()
    }

    /// `true` when bound to all interfaces (LAN-exposed). Drives
    /// [`shared_live_requires_token`].
    pub fn is_lan_exposed(self) -> bool {
        matches!(self, Self::All)
    }
}

/// What a shared-live remote client may do. Chosen by the desktop user when
/// sharing starts and fixed for the life of that server (changing it means
/// stopping and starting again, which also rotates the tunnel URL).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteAccess {
    /// Remote clients may read and watch, never mutate host state (the
    /// default — the CWE-306 guard denies every write route).
    #[default]
    ViewOnly,
    /// Remote clients holding the bearer token may do everything the desktop
    /// can: prompt agents, run terminals, edit files. Always token-gated.
    FullControl,
}

impl RemoteAccess {
    /// Map the renderer's `allowWrites` flag.
    #[must_use]
    pub const fn from_allow_writes(allow_writes: bool) -> Self {
        if allow_writes {
            Self::FullControl
        } else {
            Self::ViewOnly
        }
    }

    /// `true` when remote clients may mutate host state.
    #[must_use]
    pub const fn allows_writes(self) -> bool {
        matches!(self, Self::FullControl)
    }

    /// Stable label for logs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ViewOnly => "view_only",
            Self::FullControl => "full_control",
        }
    }
}

/// Whether the shared-live host must require the bearer token (AD-3): it is
/// ungated only on loopback with no tunnel advertised and no browser
/// automation host registered. Pages in browser tabs can reach loopback, so
/// while tabs can exist the host never serves them unauthenticated. Decided
/// BEFORE the server starts so there is never a window where an exposed host
/// is open.
#[must_use]
pub fn shared_live_requires_token(
    bind_mode: RemoteBindMode,
    tunnel_planned: bool,
    browser_host_registered: bool,
) -> bool {
    tunnel_planned || bind_mode.is_lan_exposed() || browser_host_registered
}

/// Durable inputs the desktop hands the shared-live host (AD-14).
#[derive(Clone)]
pub struct SharedLiveData {
    /// The desktop's single web store, opened once in `lib.rs` at
    /// `<app_data_dir>/store.json` inside the already-locked data dir.
    pub store: Arc<WebStore>,
    /// The desktop `app_data_dir`: the bearer token file lives here, never in
    /// the service-account state dir.
    pub data_dir: PathBuf,
}

/// Status of the desktop-hosted web server, returned to the frontend.
///
/// Field shape is preserved verbatim from the legacy PTY server so the renderer's
/// `RemoteStatus` type and status-bar UI stay unchanged.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub running: bool,
    pub url: Option<String>,
    pub port: Option<u16>,
    /// `localhost` or `all` when running; `None` when stopped.
    pub bind_mode: Option<String>,
    /// Bind host shown in the UI (`127.0.0.1` or `0.0.0.0`).
    pub bind_host: Option<String>,
    /// Ephemeral `https://*.trycloudflare.com` tunnel URL when the built-in
    /// cloudflared quick-tunnel is up; `None` when stopped or before the URL
    /// arrives. This is the SHARED link the StatusBar QR encodes and the copy
    /// button copies (never the local `url`): when the host is token-gated it
    /// carries the bearer token in the fragment (`#token=<token>`), so it is a
    /// secret — never log it (`Debug` redacts it).
    pub tunnel_url: Option<String>,
    /// `true` while running in [`RemoteAccess::FullControl`]: remote clients
    /// may mutate host state. `false` when view-only or stopped.
    pub allow_writes: bool,
    /// Administrator remote-access policy pinned at host startup.
    pub remote_policy: host_policy::RemotePolicy,
}

impl std::fmt::Debug for RemoteStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteStatus")
            .field("running", &self.running)
            .field("url", &self.url)
            .field("port", &self.port)
            .field("bind_mode", &self.bind_mode)
            .field("bind_host", &self.bind_host)
            .field("tunnel_url", &self.tunnel_url.as_ref().map(|_| "***"))
            .field("allow_writes", &self.allow_writes)
            .field("remote_policy", &self.remote_policy)
            .finish()
    }
}

impl RemoteStatus {
    fn stopped() -> Self {
        Self {
            running: false,
            url: None,
            port: None,
            bind_mode: None,
            bind_host: None,
            tunnel_url: None,
            allow_writes: false,
            remote_policy: host_policy::current(),
        }
    }

    fn running(
        addr: SocketAddr,
        bind_mode: RemoteBindMode,
        tunnel_url: Option<String>,
        access: RemoteAccess,
    ) -> Self {
        // The desktop-hosted server always binds localhost (the cloudflared
        // quick-tunnel targets it), so `url` is a concrete loopback URL — kept
        // for "open on this machine" diagnostics. The phone-reachable address
        // is `tunnel_url`, which the popover renders as a QR.
        let url = if addr.ip().is_unspecified() {
            None
        } else {
            Some(format!("http://{}:{}", addr.ip(), addr.port()))
        };
        Self {
            running: true,
            url,
            port: Some(addr.port()),
            bind_mode: Some(bind_mode.as_str().to_string()),
            bind_host: Some(bind_mode.display_host().to_string()),
            tunnel_url,
            allow_writes: access.allows_writes(),
            remote_policy: host_policy::current(),
        }
    }
}

/// Running server handle — owns the shutdown signal, the serve task handle, and
/// the bound address.
struct RemoteServer {
    shutdown_tx: Option<oneshot::Sender<()>>,
    /// The spawned `axum::serve` task. Stored (not dropped) so `stop()` can
    /// await its graceful drain and `status()` can detect a dead task.
    serve_handle: Option<tokio::task::JoinHandle<()>>,
    addr: SocketAddr,
    route_dir: PathBuf,
    bind_mode: RemoteBindMode,
    /// What remote clients may do, fixed at start.
    access: RemoteAccess,
    /// Ephemeral trycloudflare URL (set when the quick-tunnel came up). Stored
    /// bare; `status()` appends the token fragment when the host is gated.
    tunnel_url: Option<String>,
    /// The bearer gate when this host requires the token (tunnel/non-loopback);
    /// `None` for an ungated loopback host. Owns the secret used to build the
    /// shared URL — never logged.
    web_auth: Option<Arc<WebAuth>>,
    /// `true` once the cloudflared watchdog observed the child exit. Read by
    /// `status()` (sync) to drop the stale `tunnel_url` so the renderer poller
    /// clears the QR (it would otherwise offer a link that yields "This site
    /// can't be reached"). `None` when no tunnel is attached.
    tunnel_dead: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The attachment epoch the watchdog must match before it may withdraw the
    /// tunnel route. A new attachment invalidates every older watchdog.
    tunnel_generation: u64,
    /// The watchdog task owning the cloudflared child: it `wait()`s for exit
    /// then flips `tunnel_dead`. Aborted on `stop()`/`Drop` so the owned child
    /// is reaped via `kill_on_drop` — the child is NOT held here directly,
    /// which keeps `status()` sync (no try_wait-across-`.await` dance).
    tunnel_watchdog: Option<tokio::task::JoinHandle<()>>,
    /// Withdraws the tunnel when End-to-end encrypted only is switched on
    /// while it runs. Aborted with the server.
    e2ee_guard: Option<tokio::task::JoinHandle<()>>,
}

impl RemoteServer {
    fn tunnel_child_dead(&self) -> bool {
        self.tunnel_dead
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// `true` while the spawned serve task is still listening. Shared by
    /// `status()` and `current_public_url()` so neither advertises a dead
    /// listener. A missing handle is treated as live, matching the previous
    /// `task_finished` polarity; the handle is only taken as the server is
    /// removed from the state slot during `stop()`.
    fn listener_live(&self) -> bool {
        match &self.serve_handle {
            Some(handle) => !handle.is_finished(),
            None => true,
        }
    }
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        // Best-effort graceful shutdown on drop (e.g. app exit). Signal the
        // serve task to drain; the JoinHandle is left to the runtime to reap
        // (awaiting it in `Drop` isn't possible — `Drop` is sync).
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        // Abort the cloudflared watchdog so the child it owns is reaped via
        // `kill_on_drop` (the child lives inside the watchdog task; aborting
        // drops its future → drops the child). Without this, dropping the
        // JoinHandle would detach the task and the cloudflared process could
        // outlive the server on a hard exit where `stop()` never ran.
        if let Some(handle) = self.tunnel_watchdog.take() {
            handle.abort();
        }
        if let Some(handle) = self.e2ee_guard.take() {
            handle.abort();
        }
    }
}

/// Kill the attached tunnel child and drop its URL and routes, keeping the
/// listener (the Troupe Connect relay still forwards to it). `true` when a
/// tunnel was attached.
fn withdraw_tunnel(
    inner: &std::sync::Mutex<Option<RemoteServer>>,
    tunnel_active: &AtomicBool,
    route_source: usize,
) -> bool {
    let mut slot = inner.lock().unwrap();
    let Some(server) = slot.as_mut() else {
        return false;
    };
    let had_tunnel = server.tunnel_url.is_some() || server.tunnel_watchdog.is_some();
    if !had_tunnel {
        return false;
    }
    if let Some(handle) = server.tunnel_watchdog.take() {
        handle.abort();
    }
    server.tunnel_url = None;
    server.tunnel_dead = None;
    server.tunnel_generation = 0;
    tunnel_active.store(false, Ordering::Relaxed);
    crate::web::auth::routes::publish_source(&server.route_dir, route_source, Vec::new());
    true
}

/// Longest [`RemoteServerState::stop`] waits for the serve task to drain.
const STOP_DRAIN_BOUND: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(test)]
type TestHook = Arc<std::sync::Mutex<Option<Box<dyn Fn() + Send>>>>;

/// Tauri-managed wrapper tracking the in-process web server's start/stop state.
pub struct RemoteServerState {
    route_source: usize,
    inner: Arc<std::sync::Mutex<Option<RemoteServer>>>,
    next_tunnel_generation: std::sync::atomic::AtomicU64,
    /// `true` only while a managed cloudflared child is attached. The sockets
    /// inside the server read this through their connection runtime before
    /// trusting Cloudflare's edge forwarding header for rate limiting.
    cloudflared_tunnel_active: Arc<AtomicBool>,
    #[cfg(test)]
    publish_routes_hook: TestHook,
    #[cfg(test)]
    tunnel_exit_hook: TestHook,
}

#[async_trait::async_trait]
impl crate::web::sink::PairingRouteProvider for RemoteServerState {
    async fn pairing_route(&self) -> Option<String> {
        self.status().tunnel_url
    }
}

impl RemoteServerState {
    pub fn new() -> Self {
        Self {
            route_source: crate::web::auth::routes::source_key(),
            inner: Arc::new(std::sync::Mutex::new(None)),
            next_tunnel_generation: std::sync::atomic::AtomicU64::new(0),
            cloudflared_tunnel_active: Arc::new(AtomicBool::new(false)),
            #[cfg(test)]
            publish_routes_hook: Arc::new(std::sync::Mutex::new(None)),
            #[cfg(test)]
            tunnel_exit_hook: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// Start the in-process web server sharing the desktop's live `AcpManager`.
    ///
    /// Builds a [`ServerConfig`] from the bind mode (OS-assigned port via
    /// `port: 0`), binds + spawns the serve loop via [`serve_router`] (which
    /// never kills agents), and stores the shutdown handle + serve task handle.
    /// Returns `Err` if a server is already running or the bind fails.
    ///
    /// The serve task's `JoinHandle` is stored so `stop()` can await its
    /// graceful drain and `status()` can detect a dead task. If a concurrent
    /// start wins the slot race, the loser signals its spawned task to drain
    /// before returning `Err` (no orphaned second server).
    ///
    /// `acp_catalog` is the desktop's own `AcpCatalogService` (opened under
    /// `<app_data_dir>/acp-catalog` in `lib.rs`). Threaded through to
    /// `serve_router` so the web/remote client can resolve the catalog through
    /// `GET /acp/catalog` + WS `list_acp_catalog`. `None` degrades to
    /// `ACP_CATALOG_UNAVAILABLE`.
    ///
    /// `acp_install` is the desktop's own `AcpInstallService` (opened under
    /// `<app_data_dir>/acp-registry-binaries` in `lib.rs`). Threaded through
    /// to `serve_router` so the web/remote client can install through
    /// `POST /acp/install` + WS `install_acp_agent`. `None` degrades to
    /// `ACP_INSTALL_UNAVAILABLE`.
    ///
    /// `tunnel_planned` is `true` when the caller will advertise a tunnel URL
    /// right after this returns (the desktop always does). Together with the
    /// bind mode it decides, BEFORE the listener binds, whether the bearer
    /// token is required ([`shared_live_requires_token`]); the token is
    /// resolved from `data.data_dir` and the shared URL carries it.
    /// `browser_host_registered` also forces the token: tab pages can reach
    /// loopback.
    ///
    /// `data.store` is the desktop's single already-opened web store; this
    /// host never opens one, so stop/start cycles reuse the same instance.
    ///
    /// Remote clients are view-only; see [`start_with_access`](Self::start_with_access).
    /// Test convenience: the desktop command always names the access level.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        &self,
        acp: Arc<AcpManager>,
        pty: Arc<PtyManager>,
        ws_relay: Arc<WsRelaySink>,
        registry: Arc<ProjectRegistry>,
        requested_bind_mode: RemoteBindMode,
        tunnel_planned: bool,
        browser_host_registered: bool,
        data: &SharedLiveData,
        acp_catalog: Option<Arc<AcpCatalogService>>,
        acp_install: Option<Arc<AcpInstallService>>,
    ) -> Result<RemoteStatus, String> {
        self.start_with_access(
            acp,
            pty,
            ws_relay,
            registry,
            requested_bind_mode,
            tunnel_planned,
            browser_host_registered,
            data,
            acp_catalog,
            acp_install,
            RemoteAccess::ViewOnly,
        )
        .await
    }

    /// [`start`](Self::start) with an explicit [`RemoteAccess`].
    ///
    /// [`RemoteAccess::FullControl`] lifts the shared-live write denial so a
    /// remote client can drive the desktop, and always requires the bearer
    /// token — even on an ungated-eligible loopback host — because a
    /// tunnelled request arrives from loopback and would otherwise be
    /// indistinguishable from a local caller.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_with_access(
        &self,
        acp: Arc<AcpManager>,
        pty: Arc<PtyManager>,
        ws_relay: Arc<WsRelaySink>,
        registry: Arc<ProjectRegistry>,
        requested_bind_mode: RemoteBindMode,
        tunnel_planned: bool,
        browser_host_registered: bool,
        data: &SharedLiveData,
        acp_catalog: Option<Arc<AcpCatalogService>>,
        acp_install: Option<Arc<AcpInstallService>>,
        access: RemoteAccess,
    ) -> Result<RemoteStatus, String> {
        let policy = host_policy::current();
        host_policy::ensure_remote_start_allowed(policy).map_err(|error| error.to_string())?;
        let access = if policy.forces_view_only() {
            if access.allows_writes() {
                warn!(
                    target: "termul::remote::host",
                    "administrator policy caps remote access at view-only; full-control request denied"
                );
            }
            RemoteAccess::ViewOnly
        } else {
            access
        };
        // The built-in cloudflared quick-tunnel forwards to localhost, so the
        // desktop-hosted server always binds localhost regardless of the
        // caller's bind mode — the LAN `all` mode is removed from the popover
        // and deferred (see spec-remote-qr-cloudflared-tunnel). The requested
        // mode no longer changes the listener, but it still feeds the token
        // decision below so a LAN request fails closed (gated) should the bind
        // ever honor it again.
        let bind_mode = RemoteBindMode::Localhost;
        {
            let slot = self.inner.lock().unwrap();
            if slot.is_some() {
                return Err("Remote server is already running".to_string());
            }
        }
        self.cloudflared_tunnel_active.store(false, Ordering::Relaxed);

        // AD-3: decide BEFORE binding whether the bearer token is required, so
        // an exposed host is never open even for an instant. The token lives
        // under the desktop's `app_data_dir` (never the service-account dir)
        // and is never logged — only its source path.
        let requires_token = shared_live_requires_token(
            requested_bind_mode,
            tunnel_planned,
            browser_host_registered,
        ) || access.allows_writes();
        let web_auth: Option<Arc<WebAuth>> =
            match auth::resolve_shared_live(requires_token, &data.data_dir)
                .map_err(|e| format!("Failed to start remote server: {e}"))?
            {
                WebAuthResolution::Ungated => {
                    info!("Shared-live web server: loopback only, no tunnel — ungated");
                    None
                }
                WebAuthResolution::Gated { auth, origin } => {
                    match &origin {
                        WebAuthOrigin::Configured => {
                            info!("Shared-live web server: bearer token required (configured)")
                        }
                        WebAuthOrigin::Loaded(path) | WebAuthOrigin::Generated(path) => info!(
                            "Shared-live web server: bearer token required (token file {})",
                            path.display()
                        ),
                    }
                    Some(auth)
                }
            };

        let cfg = ServerConfig {
            host: bind_mode.host().to_string(),
            // OS-assigned ephemeral port (avoids fixed-port conflicts).
            port: 0,
            event_log_capacity: ws_relay.event_log_capacity(),
            // Startup baseline (env or 30 minutes). The live reaper reads
            // `resolved_agent_idle_window`, which also applies App Preferences
            // when the env var is unset.
            agent_idle_window_secs: crate::web::config::desktop_agent_idle_window_secs().secs,
            agent_idle_window_locked: crate::web::config::desktop_agent_idle_window_secs()
                .from_env,
            overflow_tolerance: crate::web::config::DEFAULT_OVERFLOW_TOLERANCE,
            max_terminals_per_project: crate::web::config::DEFAULT_MAX_TERMINALS_PER_PROJECT,
            receipt_retention_secs: ws_relay.ledger().retention().as_secs(),
            // Unset until the device-state work picks values.
            partition_gc_age_secs: crate::web::config::DEFAULT_PARTITION_GC_AGE_SECS,
            partition_byte_budget: crate::web::config::DEFAULT_PARTITION_BYTE_BUDGET,
            deprecation_warnings: Vec::new(),
            // The desktop host never seeds a project: its registry is the
            // durable `<app_data_dir>/projects.json`, fed by the renderer.
            seed_project_root: None,
            // The desktop's durable registry (`<app_data_dir>/projects.json`)
            // is built once at setup and passed to `start`; the config path
            // is standalone-only.
            projects_file: None,
            sessions_dir: None,
            acp_catalog_dir: None,
            // The shared-live store is the desktop's single instance, passed to
            // `serve_router` below; this path override is never consulted.
            store_file: None,
            // Full control explicitly admits tunnelled peers classified as remote.
            allow_remote_writes: access.allows_writes(),
            // The bearer token reaches `serve_router` as the resolved
            // `WebAuth` (see `web_auth` above), not through the config.
            web_auth_token: None,
            // Same-host check only. Browser clients are served by this
            // process; the desktop app itself uses Tauri IPC, not these
            // routes. A reverse proxy that preserves the public Host header
            // matches without an extra origin.
            allowed_origins: crate::web::origin::OriginPolicy::default(),
            // `--state-dir` is standalone-only (onboard-generated launches);
            // the desktop host keeps env-based state dir resolution.
            state_dir: None,
            // Desktop shared-live is always fully configured — these
            // provenance flags only drive the standalone setup-mode gate.
            explicit_config: true,
            host_explicit: true,
            // The Rune web client the build embeds, so phones on remote
            // access can open `/rune/`, under the same environment off switch.
            rune_client: crate::web::config::rune_client_from_env(),
        };

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let shutdown = async move {
            let _ = shutdown_rx.await;
            info!("Shared-live web server shutting down…");
        };

        // A gated host serves any `Host`, as the token-gated standalone server
        // does: a rebinding page cannot present the token, and phones reach
        // the host by LAN, MagicDNS or tunnel names it cannot know in advance.
        // An ungated host stays on loopback names, so a tunnel attached to it
        // is refused.
        let host_allow = if web_auth.is_some() {
            HostAllowList::any()
        } else {
            HostAllowList::loopback()
        };
        let route_dir = data.data_dir.clone();
        let (addr, serve_handle) = serve_router(
            acp,
            Arc::clone(&pty),
            pty.terminal_events(),
            pty.cwd_tracker(),
            pty.git_tracker(),
            pty.exit_code_tracker(),
            ws_relay,
            registry,
            cfg,
            host_allow,
            shutdown,
            acp_catalog,
            acp_install,
            Arc::clone(&data.store),
            // View-only denies writes even when a peer is directly local.
            !access.allows_writes(),
            // Bearer gate: `Some` whenever the host advertises a tunnel or
            // binds beyond loopback (AD-3); `None` only for loopback-only.
            web_auth.clone(),
            // The desktop shared-live host never exposes the standalone
            // `/server/config` reconfigure routes or a `setupRequired`
            // health flag (gh-1105) — `server_admin` stays `None`.
            None,
            // Signed device state belongs with the desktop bearer token in
            // `app_data_dir`; the desktop channel carrier uses the same dir,
            // so a host-local pairing code is redeemable on this listener.
            Some(data.data_dir.clone()),
            Arc::clone(&self.cloudflared_tunnel_active),
        )
        .await
        .map_err(|e| format!("Failed to start remote server: {}", e))?;

        let status = RemoteStatus::running(addr, bind_mode, None, access);
        info!(
            access = access.as_str(),
            "Shared-live web server sharing desktop AcpManager on http://{}", addr
        );
        if access.allows_writes() {
            warn!("Shared-live web server grants FULL CONTROL to remote clients holding the token");
        }

        let mut slot = self.inner.lock().unwrap();
        if slot.is_some() {
            // Lost a concurrent-start race. Signal this spawned task to drain
            // (do NOT drop `shutdown_tx` silently — that would orphan a second
            // server that `remote_server_stop` could never reach).
            let _ = shutdown_tx.send(());
            // Let the serve task run down before discarding its handle.
            drop(serve_handle);
            return Err("Remote server is already running".to_string());
        }
        let listener_task = serve_handle.id();
        let e2ee_guard = self.spawn_e2ee_guard(route_dir.clone());
        let weak = Arc::downgrade(&self.inner);
        let source = self.route_source;
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                let Some(inner) = weak.upgrade() else { break; };
                let slot = inner.lock().unwrap();
                let Some(server) = slot.as_ref() else { break; };
                if server.serve_handle.as_ref().map(|h| h.id()) != Some(listener_task) { break; }
                if !server.listener_live() {
                    crate::web::auth::routes::clear_source(source);
                    break;
                }
            }
        });
        *slot = Some(RemoteServer {
            shutdown_tx: Some(shutdown_tx),
            serve_handle: Some(serve_handle),
            addr,
            route_dir,
            bind_mode,
            access,
            // Tunnel URL + watchdog are attached after
            // `cloudflared::start_quick_tunnel` resolves in
            // `remote_server_start` — keeps this method testable without a real
            // cloudflared binary (the lifecycle tests bind/stop/status here).
            tunnel_url: None,
            web_auth,
            tunnel_dead: None,
            tunnel_generation: 0,
            tunnel_watchdog: None,
            e2ee_guard: Some(e2ee_guard),
        });
        drop(slot);
        self.publish_routes();
        Ok(status)
    }

    /// Every Connect config change (`notify_config_changed`) re-reads
    /// End-to-end encrypted only; switching it on withdraws a running tunnel.
    fn spawn_e2ee_guard(&self, dir: PathBuf) -> tokio::task::JoinHandle<()> {
        let mut changes = crate::remote::connect_service::runtime_for_dir(&dir)
            .wake
            .subscribe();
        let inner = Arc::downgrade(&self.inner);
        let tunnel_active = Arc::clone(&self.cloudflared_tunnel_active);
        let route_source = self.route_source;
        tokio::spawn(async move {
            while changes.changed().await.is_ok() {
                let Some(inner) = inner.upgrade() else { break };
                if super::tunnel_config::public_address_blocked(&dir)
                    && withdraw_tunnel(&inner, &tunnel_active, route_source)
                {
                    info!(
                        target: "termul::remote::host",
                        "End-to-end encrypted only switched on: public tunnel stopped"
                    );
                }
            }
        })
    }

    /// Stop the in-process web server if running.
    ///
    /// Signals graceful shutdown to the serve task and awaits its drain so the
    /// standalone `serve()` "drain Axum → then kill" ordering holds on the
    /// desktop path too. Does NOT call `AcpManager::kill_all` — the desktop's
    /// live agents survive a shared-live toggle-off.
    pub async fn stop(&self) -> Result<RemoteStatus, String> {
        let server = { self.inner.lock().unwrap().take() };
        self.publish_routes();
        match server {
            Some(mut server) => {
                self.cloudflared_tunnel_active.store(false, Ordering::Relaxed);
                // Abort the cloudflared watchdog so the owned child is reaped
                // via `kill_on_drop` (the child lives inside the watchdog task;
                // aborting drops its future → drops the child). Done before
                // Axum drains so the public tunnel stops forwarding new traffic
                // before existing conns flush. An already-exited child (the
                // watchdog already completed) is a no-op.
                if let Some(handle) = server.tunnel_watchdog.take() {
                    handle.abort();
                    // Await completion of the abort so the child is reaped
                    // before we proceed (returns Err(Cancelled) — ignored).
                    let _ = handle.await;
                }
                // Signal drain, then await the serve task. It drains Axum and
                // gives upgraded `/ws` + `/terminal/ws` sockets a bounded chance
                // to close with `Close(1001)`; close delivery can time out, and
                // tasks still running after the abort grace are logged. `Drop`
                // would only signal; awaiting here enforces the serve task's
                // bounded shutdown before the caller proceeds.
                if let Some(tx) = server.shutdown_tx.take() {
                    let _ = tx.send(());
                }
                if let Some(mut handle) = server.serve_handle.take() {
                    // `axum::serve` returns on graceful-shutdown completion; a
                    // panic surfaces as `JoinError` — log, don't propagate.
                    // A connection that never finishes cannot hold the stop
                    // (and the caller's locks) forever: past the bound the
                    // serve task is aborted.
                    match tokio::time::timeout(STOP_DRAIN_BOUND, &mut handle).await {
                        Ok(Err(join_err)) if !join_err.is_cancelled() => {
                            warn!("Shared-live serve task ended unexpectedly: {join_err}");
                        }
                        Ok(_) => {}
                        Err(_) => {
                            warn!("Shared-live web server did not drain in time; aborting it");
                            handle.abort();
                            let _ = handle.await;
                        }
                    }
                }
                Ok(RemoteStatus::stopped())
            }
            None => Err("Remote server is not running".to_string()),
        }
    }

    /// Current status of the in-process web server.
    ///
    /// Also detects a dead cloudflared child: if the watchdog flag reports the
    /// child has exited, the public trycloudflare URL no longer routes, so the
    /// stale `tunnel_url` is cleared — the renderer poller then drops the QR
    /// (it would otherwise offer a link that yields "This site can't be
    /// reached"). Stays sync (reads an `AtomicBool`) so callers need no
    /// `.await`.
    pub fn status(&self) -> RemoteStatus {
        let mut slot = self.inner.lock().unwrap();
        let Some(server) = slot.as_mut() else {
            return RemoteStatus::stopped();
        };
        // If the spawned serve task has exited (error/panic), don't keep
        // reporting `running` with a dead listener — surface stopped so the
        // UI doesn't lie about a server the phone can't reach.
        if !server.listener_live() {
            crate::web::auth::routes::clear_source(self.route_source);
            return RemoteStatus::stopped();
        }
        // Clear the tunnel URL once the cloudflared watchdog reports the child
        // dead (the public URL no longer routes). Logged once: the flag stays
        // set but `tunnel_url` is cleared here so subsequent polls skip the arm.
        if server.tunnel_child_dead() && server.tunnel_url.is_some() {
            warn!("cloudflared tunnel child exited; clearing stale tunnel URL");
            server.tunnel_url = None;
        }
        // The shared link: the bare tunnel URL, plus `#token=<token>` when the
        // host is gated so a scanning device connects without manual entry.
        let shared_url = server.tunnel_url.as_deref().map(|url| match &server.web_auth {
            Some(auth) => auth.share_url(url),
            None => url.to_string(),
        });
        RemoteStatus::running(server.addr, server.bind_mode, shared_url, server.access)
    }

    /// Attach the configured tunnel (URL plus the live cloudflared child, if
    /// any) to the running server so [`status`](Self::status) reports the
    /// tunnel URL and [`stop`](Self::stop) kills the child. Called by
    /// `remote_server_start` after the server binds and cloudflared resolves.
    ///
    /// If the server stopped/died between `start` and this call, the orphaned
    /// child is killed (sync `start_kill`) so no cloudflared lingers. Keeping
    /// this out of `start` lets the server-lifecycle unit tests run without a
    /// real cloudflared binary.
    pub fn attach_tunnel(&self, url: String, child: Option<Child>) -> Result<(), String> {
        let mut child = child;
        let mut slot = self.inner.lock().unwrap();
        // Checked under the slot lock: a switch saved after this check wakes
        // the guard, which needs the same lock and then withdraws this tunnel.
        if slot
            .as_ref()
            .is_some_and(|server| super::tunnel_config::public_address_blocked(&server.route_dir))
        {
            if let Some(c) = child.as_mut() {
                let _ = c.start_kill();
            }
            return Err(super::tunnel_config::E2EE_ONLY_NO_PUBLIC_ADDRESS.to_string());
        }
        match slot.as_mut() {
            Some(server) if server.listener_live() => {
                let generation = self
                    .next_tunnel_generation
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    + 1;
                server.tunnel_generation = generation;
                if let Some(child) = child.take() {
                    self.cloudflared_tunnel_active.store(true, Ordering::Relaxed);
                    let dead_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let flag = dead_flag.clone();
                    let tunnel_active = Arc::clone(&self.cloudflared_tunnel_active);
                    // The watchdog owns the child: `wait()` for natural exit, then
                    // flag death and withdraw the route under the same server-state
                    // lock route publication uses. Aborted on `stop()`/`Drop`; at
                    // that point the owned child is reaped via its `kill_on_drop`.
                    // Owning the child in a task (not in `RemoteServer`) keeps
                    // `status()` sync — no `try_wait`-across-`.await` + no `!Send`
                    // MutexGuard hazard.
                    let route_key = self.route_source;
                    let inner = Arc::downgrade(&self.inner);
                    #[cfg(test)]
                    let exit_hook = Arc::clone(&self.tunnel_exit_hook);
                    let watchdog = tokio::spawn(async move {
                        let mut child = child;
                        let _ = child.wait().await;
                        #[cfg(test)]
                        if let Some(hook) = exit_hook.lock().unwrap().take() {
                            hook();
                        }
                        let Some(inner) = inner.upgrade() else {
                            return;
                        };
                        let mut slot = inner.lock().unwrap();
                        let Some(server) = slot.as_mut() else {
                            return;
                        };
                        if server.tunnel_generation != generation {
                            return;
                        }
                        flag.store(true, std::sync::atomic::Ordering::Relaxed);
                        crate::web::auth::routes::clear_source(route_key);
                        tunnel_active.store(false, Ordering::Relaxed);
                    });
                    server.tunnel_dead = Some(dead_flag);
                    server.tunnel_watchdog = Some(watchdog);
                }
                server.tunnel_url = Some(url);
                drop(slot);
                self.publish_tunnel_routes(generation);
                Ok(())
            }
            _ => {
                // Server gone — kill the orphan we still hold (sync).
                if let Some(c) = child.as_mut() {
                    let _ = c.start_kill();
                }
                Err("remote server stopped before tunnel attached".to_string())
            }
        }
    }

    fn publish_routes(&self) {
        self.publish_routes_for_generation(None);
    }

    fn publish_tunnel_routes(&self, generation: u64) {
        self.publish_routes_for_generation(Some(generation));
    }

    fn publish_routes_for_generation(&self, expected_generation: Option<u64>) {
        let slot = self.inner.lock().unwrap();
        if let Some(generation) = expected_generation {
            let current = slot.as_ref().is_some_and(|server| {
                server.tunnel_generation == generation && !server.tunnel_child_dead()
            });
            if !current {
                return;
            }
        }
        let public_url = slot.as_ref().filter(|s| s.listener_live() && !s.tunnel_child_dead()).and_then(|s| s.tunnel_url.clone());
        let mut routes = Vec::new();
        if let Some(server) = slot.as_ref().filter(|s| s.listener_live()) {
            if !server.tunnel_child_dead() {
                if let Some(url) = &public_url {
                    let external = server.web_auth.as_ref()
                        .and_then(|auth| auth.challenge_dir.get())
                        .and_then(|dir| super::tunnel_config::TunnelMode::load(dir).ok())
                        .is_some_and(|mode| matches!(mode, super::tunnel_config::TunnelMode::External { .. }));
                    let kind = if external { troupe_protocol::ws::RouteKind::Custom } else { troupe_protocol::ws::RouteKind::Tunnel };
                    routes.extend(crate::web::auth::routes::normalized(url, kind));
                }
            }
        }
        let dir = slot.as_ref().map(|s| &s.route_dir);
        #[cfg(test)]
        let hook = self.publish_routes_hook.lock().unwrap().take();
        #[cfg(test)]
        if let Some(hook) = hook {
            hook();
        }
        if let Some(dir) = dir {
            crate::web::auth::routes::publish_source(dir, self.route_source, routes);
        } else {
            crate::web::auth::routes::clear_source(self.route_source);
        }
    }

    /// The bare public URL currently attached to a live listener and tunnel.
    pub fn current_public_url(&self) -> Option<String> {
        let slot = self.inner.lock().unwrap();
        slot.as_ref().filter(|s| s.listener_live() && !s.tunnel_child_dead()).and_then(|s| s.tunnel_url.clone())
    }

}

impl Default for RemoteServerState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;

impl Drop for RemoteServerState {
    fn drop(&mut self) {
        crate::web::auth::routes::clear_source(self.route_source);
    }
}
