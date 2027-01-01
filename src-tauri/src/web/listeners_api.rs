//! Remote access for `troupe-server --desktop`, switched while the server
//! runs: a LAN listener and a cloudflared quick tunnel. Each is its own
//! [`serve_router`] beside the loopback listener the desktop app uses, on the
//! same `AcpManager`, relay, terminals and store, so turning one on or off,
//! or rotating its token, never restarts the server or stops an agent
//! (`serve_router` never kills agents; only `serve` does, at exit).
//!
//! Both listeners take one remote bearer token, `<state dir>/web-auth-token`,
//! the file the Tauri app's shared-live host uses. It is never the desktop
//! app's own loopback token. Rotating it replaces the file and restarts the
//! running listeners, which closes every socket that used the old token.
//!
//! Remote writes reuse the server's `--allow-remote-writes` gate: a LAN peer
//! is not loopback, so it writes only with the opt-in, and the tunnel (whose
//! peer is cloudflared on loopback) denies every write without it. A remote
//! connection is never host-local: neither listener's gate carries the
//! host-local credential. Only a host-local `/ws` client may call this API.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::{oneshot, Mutex};
use tracing::{info, warn};

use crate::acp::{AcpCatalogService, AcpInstallService, AcpManager};
use crate::pty::PtyManager;
use crate::remote::{
    cloudflared,
    tunnel_config::{ConnectTunnelChoice, TunnelMode}, RemoteAccess, RemoteBindMode, RemoteServerState,
    SharedLiveData,
};
use crate::web::auth::{self, WebAuth, WebAuthResolution, WEB_AUTH_TOKEN_FILE};
use crate::web::host_allow::HostAllowList;
use crate::web::host_policy::{self, RemotePolicy, RemotePolicyError};
use crate::web::project_registry::ProjectRegistry;
use crate::web::sink::WsRelaySink;
use crate::web::store::WebStore;
use crate::web::{serve_router, ServerConfig};

#[path = "listeners_connect_tunnel.rs"]
pub(crate) mod connect_tunnel;

/// Longest a stopping listener may take to drain before its serve task is
/// aborted. Streamed bodies already end at stop (`web::stream_cutoff`); this
/// is the backstop that keeps a stop, a rotation or the server's exit from
/// hanging on a connection that never finishes.
pub const STOP_BOUND: Duration = Duration::from_secs(5);

const ROTATE_BIND_ATTEMPTS: u32 = 5;
const ROTATE_BIND_BACKOFF: Duration = Duration::from_millis(50);

/// End every HTML preview session: a `/preview/<token>/` URL a remote
/// device learned must stop serving once its access goes.
fn close_previews() {
    let closed = crate::html_preview::registry().close_all()
        + crate::html_preview::alone::pages().close_all();
    if closed > 0 {
        info!(target: "termul::web::listeners", closed, "preview sessions closed");
    }
}

/// What a remote listener serves: the running host's pieces.
pub struct ListenerParts {
    pub acp: Arc<AcpManager>,
    pub pty: Arc<PtyManager>,
    pub relay: Arc<WsRelaySink>,
    pub registry: Arc<ProjectRegistry>,
    pub acp_catalog: Option<Arc<AcpCatalogService>>,
    pub acp_install: Option<Arc<AcpInstallService>>,
    pub store: Arc<WebStore>,
    /// The state dir: the remote token file lives here.
    pub state_dir: PathBuf,
    /// `--allow-remote-writes`.
    pub allow_remote_writes: bool,
    /// Administrator policy pinned at host startup.
    pub remote_policy: RemotePolicy,
    /// The host's Rune web client, served on the LAN listener too.
    pub rune_client: crate::web::assets::rune::RuneClient,
}

struct Lan {
    addr: SocketAddr,
    auth: Arc<WebAuth>,
    shutdown: oneshot::Sender<()>,
    serve: tokio::task::JoinHandle<()>,
}

/// The remote listeners of one host.
pub struct Listeners {
    route_source: usize,
    route_dir: PathBuf,
    lan_auth_dir: PathBuf,
    parts: ListenerParts,
    /// The LAN listener; its lock also serializes every operation.
    lan: Mutex<Option<Lan>>,
    tunnel: RemoteServerState,
    /// An external reverse proxy needs no auxiliary listener or child process;
    /// this is its advertised bare public URL while enabled.
    external_tunnel: std::sync::Mutex<Option<String>>,
    /// The operator turned the tunnel off during this run, so
    /// [`connect_tunnel`] leaves the Troupe Connect address down until the
    /// next start.
    tunnel_paused: AtomicBool,
    /// cloudflared binary override; `None` resolves the bundled or installed one.
    cloudflared_binary: Option<String>,
}

/// The LAN listener as the settings page shows it. `urls` carry the token
/// in the fragment: secrets, never logged.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LanStatus {
    pub port: u16,
    pub urls: Vec<String>,
}

/// Status snapshot for the host's remote listeners: the configured public
/// tunnel mode, whether it is running, and the share URL operator clients use.
/// No `Debug`: it carries share URLs.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListenersStatus {
    pub tunnel_mode: Option<TunnelMode>,
    pub tunnel_config_error: Option<String>,
    pub lan: Option<LanStatus>,
    /// The tunnel share URL once it is up. Quick and named tunnels carry their
    /// token fragment; an external tunnel is the bare stable URL.
    pub tunnel: Option<String>,
    pub tunnel_running: bool,
    /// Whether the Troupe Connect address can be selected, and why not.
    pub connect_tunnel: ConnectTunnelChoice,
    /// Remote clients may write (`--allow-remote-writes`).
    pub remote_writes: bool,
}

/// Failure to start or restart remote access. The administrator-policy arm
/// stays typed so transports can carry `REMOTE_POLICY_OFF` instead of guessing
/// from the message text.
#[derive(Debug)]
pub enum RemoteStartError {
    Policy(RemotePolicyError),
    Operation(String),
}

impl RemoteStartError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Policy(_) => host_policy::REMOTE_POLICY_OFF_CODE,
            Self::Operation(_) => "LISTENERS_FAILED",
        }
    }

    #[must_use]
    pub fn into_message(self) -> String {
        match self {
            Self::Policy(error) => error.to_string(),
            Self::Operation(message) => message,
        }
    }
}

impl std::fmt::Display for RemoteStartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Policy(error) => error.fmt(f),
            Self::Operation(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for RemoteStartError {}

impl From<RemotePolicyError> for RemoteStartError {
    fn from(error: RemotePolicyError) -> Self {
        Self::Policy(error)
    }
}

impl From<String> for RemoteStartError {
    fn from(message: String) -> Self {
        Self::Operation(message)
    }
}

#[async_trait::async_trait]
impl crate::web::sink::PairingRouteProvider for Listeners {
    async fn pairing_route(&self) -> Option<String> {
        let status = self.status().await;
        status
            .tunnel
            .or_else(|| status.lan.and_then(|lan| lan.urls.into_iter().next()))
    }
}

impl Listeners {
    #[must_use]
    pub fn new(parts: ListenerParts) -> Self {
        let lan_auth_dir = lan_config(0, &parts).service_account_state_dir();
        Self::with_auth_dir(parts, lan_auth_dir)
    }

    pub(crate) fn with_auth_dir(parts: ListenerParts, lan_auth_dir: PathBuf) -> Self {
        let route_dir = parts.state_dir.clone();
        Self {
            route_source: auth::routes::source_key(),
            route_dir,
            lan_auth_dir,
            parts,
            lan: Mutex::new(None),
            tunnel: RemoteServerState::new(),
            external_tunnel: std::sync::Mutex::new(None),
            tunnel_paused: AtomicBool::new(false),
            cloudflared_binary: None,
        }
    }

    #[cfg(all(test, unix))]
    pub(crate) fn with_cloudflared_for_test(mut self, binary: &str) -> Self {
        self.cloudflared_binary = Some(binary.to_string());
        self
    }

    fn access(&self) -> RemoteAccess {
        RemoteAccess::from_allow_writes(
            crate::web::remote_writes::effective(self.parts.allow_remote_writes)
                && !self.parts.remote_policy.forces_view_only(),
        )
    }

    /// The remote token's gate, loaded from or generated into the state dir.
    fn remote_gate(&self) -> Result<Arc<WebAuth>, String> {
        match auth::resolve_shared_live(true, &self.parts.state_dir)? {
            WebAuthResolution::Gated { auth, .. } => Ok(auth),
            WebAuthResolution::Ungated => Err("the remote listeners need a token".to_string()),
        }
    }

    pub async fn status(&self) -> ListenersStatus {
        let lan = self.lan.lock().await;
        self.status_with(lan.as_ref())
    }

    fn status_with(&self, lan: Option<&Lan>) -> ListenersStatus {
        let tunnel = self.tunnel.status();
        let mut external = self.external_url();
        if external.is_some()
            && crate::remote::tunnel_config::public_address_blocked(&self.parts.state_dir)
        {
            self.set_external_url(None);
            external = None;
        }
        let external_enabled = external.is_some();
        let public = self.tunnel.current_public_url().and(tunnel.tunnel_url);
        let mode = TunnelMode::load(&self.parts.state_dir);
        ListenersStatus {
            tunnel_config_error: mode.as_ref().err().map(|error| error.to_string()),
            tunnel_mode: mode.ok(),
            lan: lan.map(|lan| LanStatus {
                port: lan.addr.port(),
                urls: lan_urls(lan.addr.port())
                    .iter()
                    .map(|url| lan.auth.share_url(url))
                    .collect(),
            }),
            // A listener with no public address (withdrawn by End-to-end
            // encrypted only, or cloudflared died) is not a running tunnel.
            // Both fields come from one address so a withdrawal between two
            // reads cannot report a running tunnel with no address.
            tunnel_running: external_enabled || public.is_some(),
            tunnel: external.or(public),
            connect_tunnel: ConnectTunnelChoice::load(&self.parts.state_dir),
            remote_writes: self.access().allows_writes(),
        }
    }

    fn external_url(&self) -> Option<String> {
        self.external_tunnel.lock().unwrap().clone()
    }

    pub(crate) fn set_external_url(&self, url: Option<String>) {
        let routes = url.as_deref().and_then(|url| auth::routes::normalized(url, troupe_protocol::ws::RouteKind::Custom)).into_iter().collect();
        *self.external_tunnel.lock().unwrap() = url;
        auth::routes::publish_source(&self.route_dir, self.route_source, routes);
    }

    #[cfg(test)]
    pub(crate) fn tunnel_listener_running_for_test(&self) -> bool {
        self.tunnel.status().running
    }

    /// Bind the LAN listener on `0.0.0.0:port` (`0` picks a free port). A
    /// running listener on another port is moved; on the same port it stays.
    ///
    /// # Errors
    /// The token cannot be resolved or the port cannot be bound.
    pub async fn start_lan(&self, port: u16) -> Result<ListenersStatus, RemoteStartError> {
        host_policy::ensure_remote_start_allowed(self.parts.remote_policy)?;
        let mut lan = self.lan.lock().await;
        if lan
            .as_ref()
            .is_some_and(|running| port == 0 || running.addr.port() == port)
        {
            return Ok(self.status_with(lan.as_ref()));
        }
        if let Some(running) = lan.take() {
            stop_lan(running).await;
        }
        *lan = Some(
            self.bind_lan(port)
                .await
                .map_err(|error| RemoteStartError::Operation(error.into_message()))?,
        );
        Ok(self.status_with(lan.as_ref()))
    }

    async fn bind_lan(&self, port: u16) -> Result<Lan, LanBindError> {
        let auth = self.remote_gate().map_err(LanBindError::Other)?;
        let (shutdown, stopped) = oneshot::channel::<()>();
        let parts = &self.parts;
        let (addr, serve) = serve_router(
            Arc::clone(&parts.acp),
            Arc::clone(&parts.pty),
            parts.pty.terminal_events(),
            parts.pty.cwd_tracker(),
            parts.pty.git_tracker(),
            parts.pty.exit_code_tracker(),
            Arc::clone(&parts.relay),
            Arc::clone(&parts.registry),
            ServerConfig { state_dir: Some(self.lan_auth_dir.clone()), ..lan_config(port, parts) },
            HostAllowList::any(),
            async move {
                let _ = stopped.await;
            },
            parts.acp_catalog.clone(),
            parts.acp_install.clone(),
            Arc::clone(&parts.store),
            false,
            Some(Arc::clone(&auth)),
            None,
            Some(parts.state_dir.clone()),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
        .await
        .map_err(|error| LanBindError::from_serve_error(port, error))?;
        warn!(
            target: "termul::web::listeners",
            port = addr.port(),
            remote_writes = crate::web::remote_writes::effective(parts.allow_remote_writes),
            "LAN listener on: every device on the network that holds the remote token can connect"
        );
        Ok(Lan {
            addr,
            auth,
            shutdown,
            serve,
        })
    }

    async fn rebind_lan_after_rotation(&self, port: u16) -> Result<Lan, String> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            match self.bind_lan(port).await {
                Ok(lan) => return Ok(lan),
                Err(error) if error.is_addr_in_use() && attempt < ROTATE_BIND_ATTEMPTS => {
                    let backoff = ROTATE_BIND_BACKOFF * attempt;
                    warn!(
                        target: "termul::web::listeners",
                        port,
                        attempt,
                        backoff_ms = backoff.as_millis() as u64,
                        "LAN port still in use while rotating the token; retrying"
                    );
                    tokio::time::sleep(backoff).await;
                }
                Err(error) => return Err(error.into_message()),
            }
        }
    }

    /// Unbind the LAN listener, close its sockets and the preview sessions.
    pub async fn stop_lan(&self) -> ListenersStatus {
        let mut lan = self.lan.lock().await;
        if let Some(running) = lan.take() {
            stop_lan(running).await;
            close_previews();
        }
        self.status_with(None)
    }

    /// Start the tunnel: a loopback listener and the configured public tunnel
    /// in front of it. A supplied mode is validated and persisted first; a
    /// running tunnel is restarted only when that mode changes it.
    ///
    /// # Errors
    /// The mode is invalid, the listener or cloudflared failed to start; a
    /// newly-started listener is not left running after a tunnel failure.
    pub async fn start_tunnel(
        &self,
        replacement: Option<TunnelMode>,
    ) -> Result<ListenersStatus, RemoteStartError> {
        let lan = self.lan.lock().await;
        self.tunnel_paused.store(false, Ordering::Relaxed);
        self.start_tunnel_locked(lan.as_ref(), replacement).await
    }

    /// Bring the Troupe Connect address up when it is the configured tunnel
    /// and no live tunnel serves it: after a start, after cloudflared exited,
    /// or after the host was linked. An operator stop holds it off.
    pub(crate) async fn keep_connect_tunnel(&self) -> connect_tunnel::Pass {
        use connect_tunnel::Pass;
        let lan = self.lan.lock().await;
        if self.tunnel_paused.load(Ordering::Relaxed)
            || host_policy::ensure_remote_start_allowed(self.parts.remote_policy).is_err()
        {
            return Pass::Idle;
        }
        let Ok(mode @ TunnelMode::Managed { .. }) = TunnelMode::load(&self.parts.state_dir) else {
            return Pass::Idle;
        };
        let Ok(Some(url)) = mode.public_url() else {
            return Pass::Idle;
        };
        if self.tunnel.current_public_url().as_deref() == Some(url.as_str()) {
            return Pass::Live;
        }
        match self.start_tunnel_locked(lan.as_ref(), Some(mode)).await {
            Ok(_) => Pass::Started(url),
            Err(error) => Pass::Failed(error.into_message()),
        }
    }

    async fn start_tunnel_locked(
        &self,
        lan: Option<&Lan>,
        replacement: Option<TunnelMode>,
    ) -> Result<ListenersStatus, RemoteStartError> {
        host_policy::ensure_remote_start_allowed(self.parts.remote_policy)?;
        if crate::remote::tunnel_config::public_address_blocked(&self.parts.state_dir) {
            return Err(RemoteStartError::Operation(
                crate::remote::tunnel_config::E2EE_ONLY_NO_PUBLIC_ADDRESS.to_string(),
            ));
        }
        let (mode, changed) = self.resolve_tunnel_mode(replacement)?;
        let current = self.tunnel.status();
        if current.running {
            if !changed && current.tunnel_url.is_some() {
                return Ok(self.status_with(lan));
            }
            let _ = self.tunnel.stop().await;
        }
        if matches!(mode, TunnelMode::External { .. }) {
            if self.tunnel.status().running {
                let _ = self.tunnel.stop().await;
            }
            let url = mode
                .public_url()
                .map_err(RemoteStartError::Operation)?
                .ok_or_else(|| {
                    RemoteStartError::Operation(
                        "external tunnel mode reported no URL".to_string(),
                    )
                })?;
            self.set_external_url(Some(url));
            return Ok(self.status_with(lan));
        }
        self.set_external_url(None);
        self.open_tunnel(&mode).await?;
        Ok(self.status_with(lan))
    }

    fn resolve_tunnel_mode(
        &self,
        replacement: Option<TunnelMode>,
    ) -> Result<(TunnelMode, bool), String> {
        let current = TunnelMode::load(&self.parts.state_dir).ok();
        match replacement {
            None => match TunnelMode::load(&self.parts.state_dir) {
                Ok(mode) => Ok((mode, false)),
                Err(error) => Err(error.to_string()),
            },
            Some(TunnelMode::Managed { .. }) => {
                let mode = TunnelMode::use_connect(&self.parts.state_dir).map_err(|error| {
                    warn!(target: "termul::web::listeners", "Troupe Connect address refused: {error}");
                    error.to_string()
                })?;
                info!(target: "termul::web::listeners", "tunnel switched to the Troupe Connect address");
                // Compared with the live tunnel, not the saved mode: the saved mode can already
                // resolve to Managed while a Quick tunnel started before linking still runs.
                let live_url = self.tunnel.current_public_url();
                let changed = live_url.is_none() || live_url != mode.public_url().ok().flatten();
                Ok((mode, changed))
            }
            Some(mode) => {
                mode.public_url()?;
                let changed = current.as_ref() != Some(&mode);
                if changed {
                    mode.save(&self.parts.state_dir).map_err(|e| e.to_string())?;
                }
                Ok((mode, changed))
            }
        }
    }

    async fn open_tunnel(&self, mode: &TunnelMode) -> Result<(), RemoteStartError> {
        let port = self.start_tunnel_listener().await?;
        match cloudflared::start_configured_tunnel_with(mode, port, self.cloudflared_binary.as_deref()).await {
            Ok(tunnel) => {
                self.attach_or_stop(tunnel.url, tunnel.child).await?;
                info!(
                    target: "termul::web::listeners",
                    port,
                    access = self.access().as_str(),
                    "tunnel on"
                );
                Ok(())
            }
            Err(error) => {
                let _ = self.tunnel.stop().await;
                warn!(target: "termul::web::listeners", "tunnel failed to start: {error}");
                Err(RemoteStartError::Operation(error))
            }
        }
    }

    /// A refused attach (End-to-end encrypted only switched on while
    /// cloudflared started) must not leave the tunnel-only listener up, or
    /// the next start fails with "already running".
    async fn attach_or_stop(
        &self,
        url: String,
        child: Option<tokio::process::Child>,
    ) -> Result<(), RemoteStartError> {
        if let Err(error) = self.tunnel.attach_tunnel(url, child) {
            let _ = self.tunnel.stop().await;
            return Err(RemoteStartError::Operation(error));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn open_tunnel_without_cloudflared_for_test(
        &self,
        url: &str,
    ) -> Result<(), RemoteStartError> {
        self.start_tunnel_listener().await?;
        self.attach_or_stop(url.to_string(), None).await
    }

    async fn start_tunnel_listener(&self) -> Result<u16, RemoteStartError> {
        let parts = &self.parts;
        let started = self
            .tunnel
            .start_with_access(
                Arc::clone(&parts.acp),
                Arc::clone(&parts.pty),
                Arc::clone(&parts.relay),
                Arc::clone(&parts.registry),
                RemoteBindMode::Localhost,
                true,
                false,
                &SharedLiveData {
                    store: Arc::clone(&parts.store),
                    data_dir: parts.state_dir.clone(),
                },
                parts.acp_catalog.clone(),
                parts.acp_install.clone(),
                self.access(),
            )
            .await?;
        let Some(port) = started.port else {
            let _ = self.tunnel.stop().await;
            return Err("the tunnel listener reported no port".to_string().into());
        };
        Ok(port)
    }

    /// Stop cloudflared and the tunnel listener, closing its sockets and the
    /// preview sessions.
    pub async fn stop_tunnel(&self) -> ListenersStatus {
        let lan = self.lan.lock().await;
        self.tunnel_paused.store(true, Ordering::Relaxed);
        let external_was_enabled = self.external_url().is_some();
        self.set_external_url(None);
        if self.tunnel.stop().await.is_ok() || external_was_enabled {
            close_previews();
        }
        info!(target: "termul::web::listeners", "tunnel off");
        self.status_with(lan.as_ref())
    }

    /// Replace the remote token and restart the running listeners on it, so
    /// every remote socket that used the old token is closed. The tunnel
    /// comes back on a new URL.
    ///
    /// # Errors
    /// The token file could not be removed, or a listener failed to restart.
    pub async fn rotate_token(&self) -> Result<ListenersStatus, RemoteStartError> {
        let mut lan = self.lan.lock().await;
        let lan_port = match lan.take() {
            Some(running) => {
                let port = running.addr.port();
                stop_lan(running).await;
                Some(port)
            }
            None => None,
        };
        let tunnel_running = self.tunnel.status().running;
        if tunnel_running {
            let _ = self.tunnel.stop().await;
        }
        let token_file = self.parts.state_dir.join(WEB_AUTH_TOKEN_FILE);
        match std::fs::remove_file(&token_file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "cannot replace the remote token at {}: {error}",
                    token_file.display()
                )
                .into())
            }
        }
        self.remote_gate()?;
        close_previews();
        info!(target: "termul::web::listeners", "remote token rotated");
        if let Some(port) = lan_port {
            *lan = Some(self.rebind_lan_after_rotation(port).await?);
        }
        if tunnel_running
            && !crate::remote::tunnel_config::public_address_blocked(&self.parts.state_dir)
        {
            let mode = TunnelMode::load(&self.parts.state_dir).map_err(|e| e.to_string())?;
            self.open_tunnel(&mode).await?;
        }
        Ok(self.status_with(lan.as_ref()))
    }

    /// Change the host-wide remote-writes setting ("Allow full control") while
    /// the server runs and save it for the next start. New remote and Troupe
    /// Connect connections follow it at once; turning it off also closes the
    /// open remote write sockets with the 1012 reconnect close.
    ///
    /// # Errors
    /// Administrator policy forbids it, or the setting could not be saved.
    pub async fn set_remote_writes(&self, allow: bool) -> Result<ListenersStatus, RemoteStartError> {
        if self.parts.remote_policy.is_off() {
            return Err(RemotePolicyError.into());
        }
        if allow && self.parts.remote_policy.forces_view_only() {
            return Err(RemoteStartError::Operation(
                host_policy::ADMIN_VIEW_ONLY_MESSAGE.to_string(),
            ));
        }
        let lan = self.lan.lock().await;
        let was_allowed = crate::web::remote_writes::effective(self.parts.allow_remote_writes);
        crate::web::remote_writes::set(&self.parts.state_dir, allow)?;
        if was_allowed && !allow {
            // Capabilities are fixed per socket: end the remote sockets that
            // were granted write so they reconnect view-only.
            crate::web::remote_writes::close_write_sockets();
        }
        Ok(self.status_with(lan.as_ref()))
    }

    /// Server exit: stop both listeners and the preview sessions.
    pub async fn stop_all(&self) {
        if let Some(running) = self.lan.lock().await.take() {
            stop_lan(running).await;
        }
        self.set_external_url(None);
        let _ = self.tunnel.stop().await;
        close_previews();
        auth::routes::clear_source(self.route_source);
    }
}

enum LanBindError {
    AddrInUse(String),
    Other(String),
}

impl LanBindError {
    fn from_serve_error(
        port: u16,
        error: Box<dyn std::error::Error + Send + Sync>,
    ) -> LanBindError {
        let message = format!("cannot bind the LAN listener on port {port}: {error}");
        if error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::AddrInUse)
        {
            LanBindError::AddrInUse(message)
        } else {
            LanBindError::Other(message)
        }
    }

    fn is_addr_in_use(&self) -> bool {
        matches!(self, LanBindError::AddrInUse(_))
    }

    fn into_message(self) -> String {
        match self {
            LanBindError::AddrInUse(message) | LanBindError::Other(message) => message,
        }
    }
}

async fn stop_lan(mut lan: Lan) {
    let _ = lan.shutdown.send(());
    match tokio::time::timeout(STOP_BOUND, &mut lan.serve).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            warn!(target: "termul::web::listeners", "LAN listener task ended badly: {error}");
        }
        Err(_) => {
            warn!(
                target: "termul::web::listeners",
                bound_secs = STOP_BOUND.as_secs(),
                "LAN listener did not drain in time; aborting it"
            );
            lan.serve.abort();
            let _ = lan.serve.await;
        }
    }
    info!(target: "termul::web::listeners", port = lan.addr.port(), "LAN listener off");
}

/// The addresses a device on the network can open.
fn lan_urls(port: u16) -> Vec<String> {
    crate::server_qr::detect_lan_ipv4()
        .map(|ip| vec![format!("http://{ip}:{port}/")])
        .unwrap_or_default()
}

/// The LAN listener's config: all interfaces, the host's tuning, and the
/// host's `--allow-remote-writes`.
fn lan_config(port: u16, parts: &ListenerParts) -> ServerConfig {
    ServerConfig {
        host: RemoteBindMode::All.host().to_string(),
        port,
        event_log_capacity: parts.relay.event_log_capacity(),
        agent_idle_window_secs: crate::web::config::desktop_agent_idle_window_secs().secs,
        agent_idle_window_locked: crate::web::config::desktop_agent_idle_window_secs().from_env,
        overflow_tolerance: crate::web::config::DEFAULT_OVERFLOW_TOLERANCE,
        max_terminals_per_project: crate::web::config::DEFAULT_MAX_TERMINALS_PER_PROJECT,
        receipt_retention_secs: parts.relay.ledger().retention().as_secs(),
        partition_gc_age_secs: crate::web::config::DEFAULT_PARTITION_GC_AGE_SECS,
        partition_byte_budget: crate::web::config::DEFAULT_PARTITION_BYTE_BUDGET,
        deprecation_warnings: Vec::new(),
        seed_project_root: None,
        projects_file: None,
        sessions_dir: None,
        acp_catalog_dir: None,
        store_file: None,
        allow_remote_writes: crate::web::remote_writes::effective(parts.allow_remote_writes)
            && !parts.remote_policy.forces_view_only(),
        web_auth_token: None,
        allowed_origins: crate::web::origin::OriginPolicy::default(),
        state_dir: None,
        explicit_config: true,
        host_explicit: true,
        rune_client: parts.rune_client.clone(),
    }
}

impl Drop for Listeners {
    fn drop(&mut self) {
        auth::routes::clear_source(self.route_source);
    }
}
