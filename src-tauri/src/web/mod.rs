//! Web ACP Agent runtime — headless server + browser client support.
//!
//! This module owns the transport-neutral seams the `acp` dispatcher emits
//! through, plus the standalone Axum server (Stories 1.2–1.3) and the live WS
//! relay (Story 1.4).
//!
//! - Desktop and standalone `termul-server` both register a live
//!   [`sink::WsRelaySink`] (owns per-session event logs + seq counters +
//!   subscriber set). The desktop renderer reads it over a Tauri
//!   `ipc::Channel` ([`ws::channel`]); `termul-server` calls [`serve`].
//! - Dev static serving of `dist-web/` is [`assets`] (Story 1.3); production
//!   rust-embed embedding/serving is complete.
//!
//! Auth / sandbox land in later stories. The WS relay protocol (envelope, seq,
//! event log, cursor, tiers) is [`ws`] (Story 1.4).

pub mod push;
pub mod agent_reaper;
#[cfg(test)]
mod agent_reaper_tests;

pub mod acp_api;
pub(crate) mod answer_outside;
pub mod assets;
pub mod auth;
pub mod automation_api;
pub mod browser_policy_api;
pub mod canvas_api;
pub mod canvas_persistence_api;
pub mod capabilities;
pub mod catalog_api;
pub mod chat_activity;
pub mod chat_details;
pub mod chat_reads;
pub mod command_ledger;
pub mod comu_api;
pub mod config;
pub mod connect_api;
pub mod connection_runtime;
pub mod desktop_mode;
#[cfg(test)]
mod desktop_mode_tests;
pub mod diagnostics_api;
pub mod fs_api;
pub mod fs_watcher;
pub mod git_api;
pub mod git_diff_stat_api;
pub mod git_history_api;
pub mod git_hunk_api;
pub mod github_api;
pub mod host_allow;
pub mod hosted_browser;
pub mod host_local;
pub mod host_policy;
#[cfg(test)]
mod host_local_tests;
pub mod host_secrets;
pub mod html_preview_api;
pub mod install_api;
pub mod keepalive;
pub mod log_api;
pub mod mcp_call_api;
pub mod mcp_catalog_api;
#[cfg(test)]
pub(crate) mod log_capture;
pub mod mcp_oauth_api;
pub mod chat_image_api;
pub mod link_preview_api;
pub mod mcp_server_icon_api;
pub mod listeners_api;
pub mod remote_writes;
#[cfg(test)]
mod listeners_api_tests;
#[cfg(test)]
mod html_preview_api_tests;
#[cfg(test)]
mod link_preview_api_tests;
#[cfg(test)]
mod mcp_server_icon_api_tests;
pub mod mcp_probe_api;
pub mod mcp_registry;
pub mod openapi;
pub mod origin;
pub mod parent_watch;
#[cfg(test)]
mod parent_watch_tests;
pub(crate) mod plugin_store_file;
pub mod permissions;
pub mod presence;
pub mod project_icon_api;
pub mod project_secrets_api;
pub mod project_registry;
pub mod release_notes_api;
pub mod telemetry_api;
#[cfg(test)]
mod release_notes_api_tests;
pub mod projects_api;
pub mod prompt_turn;
pub mod starting_turns;
#[cfg(test)]
mod oauth_redirect_base_tests;
#[cfg(test)]
mod prompt_turn_tests;
#[cfg(test)]
mod prompt_turn_crew_tests;
pub mod route_deadline;
mod prompt_record;
pub mod steer_turn;
#[cfg(test)]
mod steer_turn_tests;
#[cfg(test)]
mod opencode_steer_tests;
pub mod router;
pub mod search_api;
pub mod server_config_file;
pub mod setup;
pub mod sink;
pub mod skills_api;
pub mod store;
pub mod stream_cutoff;
#[cfg(test)]
mod stream_cutoff_tests;
pub mod terminal_ws;
pub mod troupe_mcp;
pub mod watch;
pub mod worktree_api;
pub mod worktree_rename_api;
pub mod ws;

pub use config::ServerConfig;
pub use permissions::PermissionRendezvous;
pub use permissions::QuestionRendezvous;
pub use project_registry::{ProjectListPayload, ProjectRegistry, ProjectSummary};
pub use sink::{fan_out, EventSink, EventStream, StreamItem, WsRelaySink};
pub use ws::{AppState, HistoryMode, ReliabilityTier, RuntimePolicy, SequencedEvent, WsErrorCode};

use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

use crate::acp::AcpManager;
use crate::pty::PtyManager;
use crate::trackers::{CwdTracker, ExitCodeTracker, GitTracker, TerminalEventHub};
use crate::web::connection_runtime::{ConnectionRuntime, SOCKET_DRAIN_BOUND};
use crate::web::store::WebStore;

#[cfg(test)]
pub(crate) fn test_pty_manager() -> Arc<PtyManager> {
    let events = TerminalEventHub::standalone();
    let cwd = Arc::new(CwdTracker::new(events.clone()));
    let git = Arc::new(GitTracker::new(events.clone()));
    let exit = Arc::new(ExitCodeTracker::new(events.clone()));
    Arc::new(PtyManager::new(events, cwd, git, exit))
}

/// The base of the web OAuth redirect URI: `127.0.0.1` on the bound port,
/// whatever the bind address, because authorization servers accept plain http
/// only on loopback. A browser on the host machine reaches the callback
/// directly only when the server listens on all interfaces or on loopback;
/// any other browser pastes the address it landed on into
/// `POST /mcp-servers/oauth/complete`. Desktop shared-live denies all OAuth
/// control routes before this is read.
fn oauth_redirect_base(addr: SocketAddr) -> String {
    format!("http://127.0.0.1:{}", addr.port())
}

/// Bind and serve the standalone ACP HTTP server until SIGINT/SIGTERM.
///
/// `ws_relay` is the live [`WsRelaySink`] — passed to both `AcpManager::new`
/// (as an event sink) and the router (so `/ws` can subscribe clients + replay
/// cursors). On signal: drains Axum first (graceful shutdown), then kills all
/// agent subprocesses via [`AcpManager::kill_all`]. Bind failures are returned
/// to the caller. On serve error, agents are still killed before returning.
///
/// `registry` is the host's durable [`ProjectRegistry`] the router reads for
/// `GET /projects` + project-root containment checks and writes through the
/// project command service. The standalone binary opens it at startup from its
/// projects file (`--projects-file` / `$TERMUL_PROJECTS_FILE` / the state-dir
/// default); the desktop host builds its own once at setup and calls
/// [`serve_router`] directly (it never reaches this `serve` wrapper).
///
/// `acp_catalog` is the host-owned [`AcpCatalogService`] for CAP-6 / Story 8 —
/// resolves the trusted ACP catalog (OS/arch/runtime + per-agent status). The
/// standalone binary opens it under `<service_account_state_dir>/acp-catalog`;
/// the desktop host opens its own under `<app_data_dir>/acp-catalog`. `None`
/// degrades to `ACP_CATALOG_UNAVAILABLE`.
///
/// `acp_install` is the host-owned [`AcpInstallService`] for CAP-6 / Story 9 —
/// downloads + verifies (sha256) + extracts + atomically activates ACP agent
/// archives resolved from the catalog. The standalone binary opens it under
/// `<service_account_state_dir>/acp-registry-binaries`; the desktop host opens
/// its own under `<app_data_dir>/acp-registry-binaries`. `None` degrades to
/// `ACP_INSTALL_UNAVAILABLE`.
///
/// `store` is the host-owned [`WebStore`], opened by the caller AFTER the data
/// locks are held (`termul-server` opens it under the state dir or
/// `--store-file`); `serve` never opens a store itself (AD-14).
///
/// The standalone binary owns its agent lifetime end-to-end, so it kills agents
/// on exit. The desktop-hosted shared-live path calls [`serve_router`] directly
/// and must NOT kill the desktop's live agents — see [`serve_router`].
///
/// Remote access controls ([`listeners_api`]) are attached to every standalone
/// server without starting a listener; they stop before the agents do. A
/// server the desktop app did not launch also keeps its Troupe Connect address
/// up ([`listeners_api::connect_tunnel`]).
#[allow(clippy::too_many_arguments)]
pub async fn serve(
    acp: Arc<AcpManager>,
    pty: Arc<PtyManager>,
    terminal_events: TerminalEventHub,
    cwd_tracker: Arc<CwdTracker>,
    git_tracker: Arc<GitTracker>,
    exit_code_tracker: Arc<ExitCodeTracker>,
    ws_relay: Arc<WsRelaySink>,
    registry: Arc<crate::web::project_registry::ProjectRegistry>,
    mut cfg: ServerConfig,
    acp_catalog: Option<Arc<crate::acp::AcpCatalogService>>,
    acp_install: Option<Arc<crate::acp::install::AcpInstallService>>,
    store: Arc<WebStore>,
    web_auth: Option<Arc<auth::WebAuth>>,
    desktop_host: bool,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let remote_policy = host_policy::load_at_startup();
    if remote_policy.forces_view_only() && cfg.allow_remote_writes {
        warn!(
            target: "termul::web::host_policy",
            policy = remote_policy.as_str(),
            "administrator policy disables remote writes despite --allow-remote-writes"
        );
        cfg.allow_remote_writes = false;
    }
    // A new install asks before a new device joins; an existing registry keeps
    // the owner's saved choice. A seed that fails doesn't stop the local service
    // the desktop app runs on: remote auth seeds again before it opens.
    match crate::web::auth::registry::DeviceRegistry::seed_new_install(&cfg.service_account_state_dir()) {
        Ok(true) => info!(target: "termul::web::auth", "new install: new devices ask before they join"),
        Ok(false) => {}
        Err(_) => warn!(target: "termul::web::auth", "could not write the first device registry"),
    }
    // The owner's saved "Allow full control" choice (#2840) wins over the
    // startup flag; administrator policy still caps it in the write predicate.
    if let Some(saved) = remote_writes::load(&cfg.service_account_state_dir()) {
        if cfg.allow_remote_writes && !saved {
            warn!(
                target: "termul::web::remote_writes",
                "the saved \"Let my devices make changes\" choice turns remote writes off despite --allow-remote-writes"
            );
        }
        cfg.allow_remote_writes = saved && !remote_policy.forces_view_only();
    }
    let connect_tunnel_keeper = {
        let listeners = Arc::new(listeners_api::Listeners::new(listeners_api::ListenerParts {
            acp: Arc::clone(&acp),
            pty: Arc::clone(&pty),
            relay: Arc::clone(&ws_relay),
            registry: Arc::clone(&registry),
            acp_catalog: acp_catalog.clone(),
            acp_install: acp_install.clone(),
            store: Arc::clone(&store),
            state_dir: cfg.service_account_state_dir(),
            allow_remote_writes: cfg.allow_remote_writes,
            remote_policy,
            rune_client: cfg.rune_client.clone(),
        }));
        ws_relay.set_listeners(Some(Arc::clone(&listeners)));
        let keeper = (!desktop_host).then(|| {
            listeners_api::connect_tunnel::spawn(&listeners, listeners_api::connect_tunnel::CHECK_EVERY)
        });
        ws_relay.set_pairing_route_provider(Some(listeners));
        keeper
    };
    let listeners_relay = Arc::clone(&ws_relay);
    // Idle agent reaper (standalone server; the desktop starts its own from
    // `lib.rs` — see the module doc for why this is NOT in `serve_router`).
    // The shutdown future resolves
    // on SIGINT/SIGTERM OR when the router task finishes for any other reason
    // (bind failure, panic, early exit) so `serve` never hangs waiting on a
    // reaper whose signal can no longer arrive in-process.
    let (reaper_stop_tx, reaper_stop_rx) = tokio::sync::oneshot::channel::<()>();
    // A flag or env var locks the window. The 30-minute default stays open so
    // Settings can change it.
    agent_reaper::install_agent_idle_baseline(
        cfg.agent_idle_window_secs,
        crate::web::config::server_agent_idle_window_lock(&cfg),
    );
    let reaper_handle = agent_reaper::spawn_agent_idle_reaper(
        acp.clone(),
        agent_reaper::live_agent_idle_window,
        Box::pin(async move {
            tokio::select! {
                _ = shutdown_signal_future() => {}
                _ = reaper_stop_rx => {}
            }
        }),
    );

    crate::web::project_registry::install(registry.clone());

    // The automation engine, like the reaper, belongs to this process and
    // not to `serve_router`. Its data lives in the locked state dir.
    let (automations, automation_engine) = {
        let roots_registry = registry.clone();
        let project_roots: crate::automation::engine::ProjectRoots =
            Arc::new(move |project_id| roots_registry.canonical_root(project_id));
        let mcp_servers = crate::automation::mcp::store_servers(store.clone());
        match crate::automation::service::AutomationService::open(
            &cfg.service_account_state_dir(),
            acp.clone(),
            project_roots,
            mcp_servers,
            Some(crate::crew::routine_chat::HostMemberChats::new(
                acp.clone(),
                ws_relay.clone(),
            )),
        ) {
            Ok(service) => {
                let service = Arc::new(service);
                if let Some(crew) = crate::crew::installed() {
                    crate::crew::routine_watch::delete_orphans(&service, &crew);
                }
                let engine = service
                    .engine()
                    .start(&tokio::runtime::Handle::current());
                tokio::spawn(crate::web::automation_api::forward_changes(
                    service.subscribe(),
                    ws_relay.clone(),
                ));
                tokio::spawn(crate::crew::routine_watch::forward_changes(
                    service.subscribe(),
                    Arc::downgrade(&service),
                    ws_relay.clone(),
                ));
                (Some(service), Some(engine))
            }
            Err(e) => {
                error!("automations unavailable: {e}");
                (None, None)
            }
        }
    };
    crate::crew::rooms::start_queue(automations, &tokio::runtime::Handle::current());
    crate::crew::messenger::start(
        &cfg.service_account_state_dir(),
        Arc::clone(&ws_relay),
        &tokio::runtime::Handle::current(),
    );

    let host_allow = if web_auth.is_some() {
        host_allow::HostAllowList::any()
    } else {
        info!("No bearer token: answering only IP literals, localhost and --allowed-origins hosts");
        host_allow::HostAllowList::from_origins(&cfg.allowed_origins)
    };

    // Every standalone server mints the owner-only host-local credential,
    // gated or not: the devices CLI uses it for loopback control even on an
    // unauthenticated loopback deployment. When the legacy bearer gate exists
    // it also accepts the credential for host-local socket carriers.
    let host_local_credential = match host_local::issue(&cfg.service_account_state_dir()) {
        Ok((credential, path)) => {
            if let Some(auth) = web_auth.as_ref() {
                auth.set_host_local_credential(credential.clone());
            }
            info!(
                "troupe-server: host-local credential written to {}",
                path.display()
            );
            Some(credential)
        }
        Err(error) => {
            warn!("troupe-server: no host-local clients this run: {error}");
            None
        }
    };

    // gh-1105: the standalone `termul-server` exposes the `/server/config`
    // reconfigure routes + the `/health` `setupRequired` flag — build the
    // admin context BEFORE `cfg` is moved into `serve_router`. The desktop
    // shared-live host calls `serve_router` directly and passes `None`.
    let mut server_admin_context = server_config_file::ServerAdminContext::from_config(&cfg);
    server_admin_context.host_local_credential = host_local_credential;
    let server_admin = Some(server_admin_context);
    let (_addr, handle) = serve_router(
        acp.clone(),
        pty.clone(),
        terminal_events,
        cwd_tracker,
        git_tracker,
        exit_code_tracker,
        ws_relay,
        registry,
        cfg,
        host_allow,
        // Figcraft canvases save through their renderer's socket (AD-31), so
        // they flush before the sockets are told to close.
        async {
            shutdown_signal_future().await;
            crate::canvas::static_server::close_all_canvases_bounded().await;
        },
        acp_catalog,
        acp_install,
        store,
        // Standalone binary is NOT shared-live — its admission path is the
        // `--allow-remote-writes` opt-in, not a deployment-mode deny.
        false,
        web_auth,
        server_admin,
        None,
        Arc::new(AtomicBool::new(false)),
    )
    .await?;

    let serve_result = handle.await;

    // The remote listeners drain their sockets before the agents stop.
    if let Some(keeper) = connect_tunnel_keeper {
        keeper.abort();
    }
    if let Some(listeners) = listeners_relay.listeners() {
        listeners.stop_all().await;
        listeners_relay.set_listeners(None);
        listeners_relay.set_pairing_route_provider(None);
    }

    // Reap loop cleanup: signal it to stop (no-op if the OS signal already
    // resolved its shutdown future) and join so a slow sweep cannot leak the
    // task past serve's own cleanup path.
    let _ = reaper_stop_tx.send(());
    let _ = reaper_handle.await;
    if let Some(engine) = &automation_engine {
        engine.stop().await;
    }
    crate::crew::messenger::stop().await;

    // Cleanup: always attempt ALL resource cleanup even if one step fails.
    // PTY cleanup must not be skipped because ACP persistence errored.
    let mut cleanup_errors: Vec<Box<dyn std::error::Error + Send + Sync>> = Vec::new();

    // Order is load-bearing (#842 / #880): `kill_all_checked` stops agents
    // and leaves session writers installed. `shutdown_persistence` then
    // drains each writer, appends the interrupted marker for an open turn,
    // and persists status closed. A single-agent kill does not take this
    // path and does not write that marker.
    if let Err(e) = acp.kill_all_checked().await {
        let e: Box<dyn std::error::Error + Send + Sync> = e.into();
        log::error!("[troupe-server] ACP kill_all failed during shutdown: {e}");
        cleanup_errors.push(e);
    }
    if let Some(crew) = crate::crew::installed() {
        crew.save_rule_uses();
    }
    if let Err(e) = acp.shutdown_persistence().await {
        let e: Box<dyn std::error::Error + Send + Sync> = e.into();
        log::error!("[troupe-server] ACP persistence shutdown failed: {e}");
        cleanup_errors.push(e);
    }
    // PTY cleanup always runs — never skip terminal process-tree kill.
    pty.kill_all().await;

    if let Some(first) = cleanup_errors.into_iter().next() {
        return Err(first);
    }

    match serve_result {
        Ok(()) => {
            info!("troupe-server stopped");
            Ok(())
        }
        Err(join_err) if join_err.is_cancelled() => {
            warn!("troupe-server serve task cancelled");
            Ok(())
        }
        Err(join_err) => Err(Box::new(join_err)),
    }
}

/// Startup record of the Rune web client setting.
fn log_rune_web_client(client: &assets::rune::RuneClient) {
    let dir = match client {
        assets::rune::RuneClient::Off => return,
        assets::rune::RuneClient::Embedded => {
            info!(
                target: "termul::web::rune",
                "Rune web client served at {} (and at / by default) from the embedded bundle",
                assets::rune::MOUNT
            );
            return;
        }
        assets::rune::RuneClient::Dir(dir) => dir,
    };
    if dir.join("index.html").is_file() {
        info!(
            target: "termul::web::rune",
            "Rune web client served at {} (and at / by default) from {}",
            assets::rune::MOUNT,
            dir.display()
        );
    } else {
        warn!(
            target: "termul::web::rune",
            "Rune web client is on but {} has no index.html; {} will answer 404 and / stays on \
             the classic client",
            dir.display(),
            assets::rune::MOUNT
        );
    }
}

/// Bind the Axum router and spawn the serve loop with an external shutdown.
///
/// Binds the listener synchronously (so the caller learns the bound address
/// before serving starts), warns when `dist-web/` is missing, then spawns the
/// `axum::serve` loop on the current runtime. The returned [`JoinHandle`]
/// completes when the server has drained on shutdown or errored; the bound
/// [`SocketAddr`] is returned immediately so the host manager can build the
/// URL without waiting for the server to stop.
///
/// **Does NOT call `kill_all`** — the caller owns the agent-lifetime decision.
/// The standalone binary wraps this + adds `kill_all` in [`serve`]; the
/// desktop-hosted shared-live server (`remote/host.rs`) calls this directly so
/// toggling the server off never kills the desktop's live agents.
///
/// `store` is the host's already-opened [`WebStore`]. `serve_router` never
/// opens or locks one: the desktop shared-live host passes the single
/// instance opened once in `lib.rs` under `app_data_dir`, so stop/start
/// cycles reuse it (AD-14).
///
/// `web_auth` is the token gate threaded into the router + `/ws` +
/// `/terminal/ws`. `None` keeps every endpoint ungated (loopback-only hosts);
/// the desktop shared-live host passes `Some` whenever it advertises a tunnel
/// or binds beyond loopback (AD-3).
///
/// `host_allow` is the `Host` allow-list the router enforces.
///
/// `server_admin` is the standalone server's host-administration context
/// (gh-1105): `Some` enables the `/server/config` reconfigure routes and the
/// `/health` `setupRequired` probe. `web::serve` builds it from the merged
/// config; the desktop shared-live host (`remote/host.rs`) passes `None` so
/// those routes are never registered.
#[allow(clippy::too_many_arguments)]
pub async fn serve_router(
    acp: Arc<AcpManager>,
    pty: Arc<PtyManager>,
    terminal_events: TerminalEventHub,
    cwd_tracker: Arc<CwdTracker>,
    git_tracker: Arc<GitTracker>,
    exit_code_tracker: Arc<ExitCodeTracker>,
    ws_relay: Arc<WsRelaySink>,
    registry: Arc<crate::web::project_registry::ProjectRegistry>,
    cfg: ServerConfig,
    host_allow: host_allow::HostAllowList,
    shutdown: impl Future<Output = ()> + Send + 'static,
    acp_catalog: Option<Arc<crate::acp::AcpCatalogService>>,
    acp_install: Option<Arc<crate::acp::install::AcpInstallService>>,
    store: Arc<WebStore>,
    shared_live_writes_denied: bool,
    web_auth: Option<Arc<auth::WebAuth>>,
    server_admin: Option<server_config_file::ServerAdminContext>,
    remote_auth_dir: Option<PathBuf>,
    cloudflared_tunnel_active: Arc<AtomicBool>,
) -> Result<(SocketAddr, JoinHandle<()>), Box<dyn std::error::Error + Send + Sync>> {
    let bind_addr = cfg.bind_addr().ok_or_else(|| {
        format!(
            "invalid host '{}': use 127.0.0.1 (default) or 0.0.0.0 (expose)",
            cfg.host
        )
    })?;

    let listener = TcpListener::bind(bind_addr).await?;
    let addr = listener.local_addr()?;
    let control_discovery_dir = server_admin.as_ref().map(|admin| admin.state_dir.clone());
    if let Some(dir) = control_discovery_dir.as_ref() {
        let control_available = server_admin
            .as_ref()
            .is_some_and(|admin| admin.host_local_credential.is_some());
        if control_available {
            if let Err(error) = crate::server_devices::write_control_discovery(dir, addr.port()) {
                warn!("troupe-server: local device-control discovery unavailable: {error}");
            }
        } else {
            // Without this boot's host-local credential the control routes are
            // closed; never leave a stale discovery file pointing clients at
            // a port where their credential can only fail.
            crate::server_devices::remove_control_discovery(dir);
        }
    }
    let owned_port = crate::host_perimeter::OwnedPort::claim(addr.port());
    // The router serves `/preview/<token>/`; the browser host may load those
    // pages (and nothing else) from this own port (`perimeter::Policy`).
    let preview_port = crate::html_preview::ServingPort::claim(addr.port());
    info!("ACP web server listening on http://{}", addr);
    crate::telemetry::app_ready();

    // Only warn when NEITHER the on-disk `dist-web/` (dev) NOR the embedded
    // bundle (release binary) can serve the UI — a shipped binary embeds the UI
    // even though the compile-time `dist-web/` path does not exist on disk.
    if !assets::web_ui_available() {
        warn!(
            "dist-web/index.html not found at {:?} — run `bun run build:web` before browsing; \
             /health still works, static routes will 404",
            assets::dist_web_dir()
        );
    }

    // Advertise `Server` history mode when the host-owned file-backed
    // `SessionPersistence` is attached to the relay (both desktop shared-live
    // and the standalone VPS attach it now — CAP-2). Otherwise the web client
    // negotiates `live_only` (no stored transcript mirror).
    let history_mode = if ws_relay.persistence().is_some() {
        HistoryMode::Server
    } else {
        HistoryMode::LiveOnly
    };
    // The boundary is "inside any registered project"; there is no single host
    // project root. Only the removed `--project-root` flag (or its
    // `$TERMUL_PROJECT_ROOT` fallback) seeds one in-memory project, and only
    // while the registry has no usable project — a registry with real
    // projects ignores it. The desktop host never passes one.
    if let Some(seed_root) = cfg.seed_project_root.as_deref() {
        registry.seed_root_if_no_usable_project(seed_root);
        if !registry.is_within_any_registered_root(seed_root) {
            warn!(
                "configured project root '{}' is not inside any registered project; \
                 git/worktree/search/skills/canvas and remote /fs writes only accept \
                 registered project roots",
                seed_root.display()
            );
        }
    }
    // AD-19: one shutdown handle + overflow tolerance for every socket this
    // host upgrades. Remote listeners may override the device-identity state
    // dir: desktop shared-live keeps it in the desktop data dir rather than
    // the standalone service-account dir.
    let connections = remote_auth_dir
        .map_or_else(
            || ConnectionRuntime::from_config(&cfg),
            |dir| ConnectionRuntime::new(cfg.overflow_tolerance).with_remote_auth_dir(dir),
        )
        .with_cloudflared_tunnel_active(cloudflared_tunnel_active);
    let route_dir = connections.remote_auth_dir().cloned().or_else(|| web_auth.as_ref().and_then(|a| a.challenge_dir.get().cloned())).unwrap_or_default();
    let advertised_routes = auth::routes::ListenerRoutes::new(&route_dir, addr, cfg.allowed_origins.clone());
    ws_relay.set_push_state_dir(route_dir.clone());
    let push_dispatcher = push::lifecycle::PushDispatcherLease::start(&route_dir);
    let connect_daemon = crate::remote::connect_relay::ConnectDaemonLease::start(
        &route_dir,
        addr,
        Arc::clone(&registry),
    );
    // A serve start is a new host epoch for the watch hub: a client that sees
    // the epoch change rebuilds its watched state from a fresh full-state frame.
    ws_relay.watches().renew_epoch();
    info!(target: "termul::web::watch", "watch hub host epoch renewed for this serve start");
    let store_for_gc = Arc::clone(&store);
    // Every change of a project's terminal set reaches its `terminals` watchers.
    crate::web::watch::attach_terminal_set_observer(&pty, &ws_relay);
    let socket_shutdown = connections.shutdown.clone();
    let http_bridge = connections.clone();
    log_rune_web_client(&cfg.rune_client);
    let app = router::router(
        Arc::clone(&acp),
        pty,
        terminal_events,
        cwd_tracker,
        git_tracker,
        exit_code_tracker,
        Arc::clone(&ws_relay),
        Arc::clone(&registry),
        history_mode,
        acp_catalog,
        acp_install,
        Some(store),
        cfg.allow_remote_writes,
        shared_live_writes_denied,
        oauth_redirect_base(addr),
        web_auth,
        cfg.allowed_origins.clone(),
        host_allow,
        connections,
        server_admin,
        cfg.rune_client.clone(),
    )
    .layer(axum::middleware::from_fn_with_state(
        socket_shutdown.stop_token(),
        stream_cutoff::end_streams_on_stop,
    ));
    // `http.invoke` replays workspace requests through this same router.
    http_bridge.install_http_bridge(app.clone());

    // Stale device partitions are swept daily while this host serves; the
    // task stops with it (the desktop shared-live host starts and stops).
    let store_gc = store::spawn_gc_task(store_for_gc, Arc::clone(ws_relay.presence()));
    let handle = tokio::spawn(async move {
        let _owned_port = owned_port;
        let _preview_port = preview_port;
        // Patch D: `into_make_service_with_connect_info::<SocketAddr>()` so
        // the fs WRITE routes can extract `ConnectInfo<SocketAddr>` for the
        // localhost-only guard. Read routes and `/ws` are unaffected.
        //
        // Axum's graceful shutdown only drains plain HTTP requests: an
        // upgraded socket is handed to a detached task. So the stop signal
        // also tells every admitted `/ws` + `/terminal/ws` socket to close
        // (`Close(1001)`), and the task below awaits them before it reports
        // the server stopped.
        let begin_socket_shutdown = socket_shutdown.clone();
        let serve_result = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            shutdown.await;
            begin_socket_shutdown.begin();
        })
        .await
        .inspect_err(|e| error!("ACP web server error: {}", e));

        drop(advertised_routes);
        connect_daemon.stop().await;
        push_dispatcher.stop().await;
        // Also reached when the server errored rather than being stopped.
        socket_shutdown.begin();
        http_bridge.clear_http_bridge();
        let stragglers = socket_shutdown.drain(SOCKET_DRAIN_BOUND).await;
        if stragglers > 0 {
            error!("ACP web server stopped with {stragglers} socket task(s) still running");
        }

        store_gc.abort();
        match serve_result {
            Ok(()) => info!("ACP web server stopped"),
            Err(e) => error!("ACP web server stopped with error: {}", e),
        }
        if let Some(dir) = control_discovery_dir.as_ref() {
            crate::server_devices::remove_control_discovery(dir);
        }
    });

    Ok((addr, handle))
}

/// Build the shutdown-signal future for the standalone binary path.
///
/// Waits for Ctrl-C (SIGINT) or, on Unix, SIGTERM. On signal-handler setup
/// failure, parks forever rather than completing (which would stop the server
/// immediately). The desktop-hosted path uses an `oneshot`-driven shutdown
/// instead.
async fn shutdown_signal_future() {
    match shutdown_signal().await {
        Ok(()) => info!("troupe-server shutting down…"),
        Err(e) => {
            warn!("shutdown signal setup failed ({e}); serving until process exit");
            // Do not complete the shutdown future — that would stop the
            // server immediately. Park until the process is killed.
            std::future::pending::<()>().await;
        }
    }
}

/// The in-process stop request ([`request_shutdown`]).
fn shutdown_request() -> &'static tokio::sync::watch::Sender<bool> {
    static REQUEST: std::sync::OnceLock<tokio::sync::watch::Sender<bool>> =
        std::sync::OnceLock::new();
    REQUEST.get_or_init(|| tokio::sync::watch::channel(false).0)
}

/// Stop the standalone server as SIGTERM would: every waiter on the shutdown
/// signal resolves, including ones that start waiting later.
pub fn request_shutdown() {
    shutdown_request().send_replace(true);
}

async fn shutdown_requested() {
    let mut requested = shutdown_request().subscribe();
    if requested.wait_for(|stop| *stop).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Wait for Ctrl-C (SIGINT), on Unix SIGTERM, or [`request_shutdown`].
///
/// Returns `Err` if signal handlers cannot be installed (no `expect`/`unwrap`).
async fn shutdown_signal() -> Result<(), std::io::Error> {
    let ctrl_c = tokio::signal::ctrl_c();

    #[cfg(unix)]
    {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = ctrl_c => result?,
            _ = sigterm.recv() => {},
            () = shutdown_requested() => {},
        }
        Ok(())
    }

    #[cfg(not(unix))]
    {
        // Windows: Ctrl-C / console ctrl handler via tokio. SIGTERM is not a
        // portable Win32 signal; service-stop is out of scope for this scaffold.
        tokio::select! {
            result = ctrl_c => result,
            () = shutdown_requested() => Ok(()),
        }
    }
}
