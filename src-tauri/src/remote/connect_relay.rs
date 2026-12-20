//! Outbound Troupe Connect relay daemon (`#2386`).
//!
//! Maintains the host's outbound WebSocket to `<connect>/v1/relay/<hostId>/host`
//! plus a 30-second heartbeat loop. Every relayed `/ws` and `/terminal/ws`
//! channel completes the [`HostE2eePending`] ECDH + signed `HostIdentity`
//! handshake before exchanging AES-256-GCM frames, and every forwarded local
//! connection carries `X-Forwarded-For: 203.0.113.1` so `effective_peer` never
//! treats relayed peers as host-local loopback (`#2506`).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::remote::connect_service::{
    allowed_app_origins_for_config, clear_pending_headless_if_matching, normalized_key, now_ms,
    poll_headless_link_once, retry_pending_unlink, runtime_for_dir, send_heartbeat,
    sign_relay_host_auth, LinkHealth,
};
use crate::remote::connect_relay_auth::{RelayAuthWatch, RELAY_AUTH_DEADLINE};
use crate::remote::e2ee::{E2eeClientFrame, HostE2eePending};
use crate::remote::relay_channel_tag;
use crate::web::auth::{
    connect_grant::{ConnectConfigFile, PendingHeadlessRequest},
    identity::HostIdentity,
};
use crate::web::project_registry::ProjectRegistry;

#[path = "connect_relay_budget.rs"]
mod budget;
#[path = "connect_relay_ws.rs"]
mod ws;

use ws::connect_ws;

use budget::{
    prune_ended_channels, BudgetedRx, ChannelInbox, RelayOutbox, CHANNEL_IN_BUDGET_BYTES,
    OUT_ENQUEUE_TIMEOUT, RELAY_OUT_BUDGET_BYTES,
};

const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);
const RECONNECT_BACKOFF: Duration = Duration::from_secs(2);
const CLI_POLL_INTERVAL: Duration = Duration::from_secs(2);
const TRANSIENT_POLL_BACKOFF_SECS: &[u64] = &[2, 4, 8, 15];
const RELAY_FORWARDED_IP: &str = "203.0.113.1";
const RELAY_WRITE_TIMEOUT: Duration = Duration::from_secs(15);
const PENDING_UNLINK_RETRY: Duration = Duration::from_secs(60);
/// Heartbeat spacing while Connect has forgotten this host: a relink, not a
/// retry, is what fixes it, so the beats only notice a restored record.
const LINK_LOST_RETRY_SECS: &[u64] = &[30, 60, 120, 300, 600];

/// How the host proves its relay socket still reaches Connect. A socket Connect
/// lost without closing the TCP connection never errors on read, so the host
/// pings it and drops it once Connect has sent nothing for `idle_timeout`.
#[derive(Clone, Copy)]
pub(crate) struct RelayKeepalive {
    pub(crate) ping_every: Duration,
    pub(crate) idle_timeout: Duration,
}

/// Three missed Pongs end the session.
const RELAY_KEEPALIVE: RelayKeepalive = RelayKeepalive {
    ping_every: crate::web::keepalive::PING_INTERVAL,
    idle_timeout: Duration::from_secs(60),
};

pub(crate) fn link_lost_retry_delay(failed_beats: u32) -> Duration {
    let idx = (failed_beats.max(1) as usize - 1).min(LINK_LOST_RETRY_SECS.len() - 1);
    Duration::from_secs(LINK_LOST_RETRY_SECS[idx])
}

/// Store a relay-loop error, logging it only when it differs from the last one.
pub(crate) fn record_relay_error(state_dir: &Path, err: String) {
    let rt = runtime_for_dir(state_dir);
    let mut last = rt.last_error.lock();
    if last.as_deref() != Some(err.as_str()) {
        log::warn!("Troupe Connect relay session failed: {err}");
    }
    *last = Some(err);
}

struct AbortOnDrop(Option<JoinHandle<()>>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ControlFrame {
    #[serde(rename_all = "camelCase")]
    WsOpen { channel_id: String, target: String },
    #[serde(rename_all = "camelCase")]
    WsFrame { channel_id: String, data: String, #[serde(default)] binary: bool },
    #[serde(rename_all = "camelCase")]
    WsClose { channel_id: String },
    #[serde(rename_all = "camelCase")]
    HttpReq {
        req_id: String,
        method: String,
        path: String,
        #[serde(default)]
        headers: HashMap<String, String>,
        #[serde(default)]
        body_b64: String,
    },
    #[serde(rename_all = "camelCase")]
    HttpRes {
        req_id: String,
        status: u16,
        headers: HashMap<String, String>,
        body_b64: String,
    },
}

struct ActiveConnectDaemon {
    /// Listener endpoints in start order; the first is the port the daemon serves.
    leases: Vec<(u64, u16)>,
    port_tx: tokio::sync::watch::Sender<u16>,
    stop_tx: Option<tokio::sync::watch::Sender<bool>>,
    join: Option<JoinHandle<()>>,
}

fn active_daemons() -> &'static parking_lot::Mutex<HashMap<PathBuf, ActiveConnectDaemon>> {
    static DAEMONS: OnceLock<parking_lot::Mutex<HashMap<PathBuf, ActiveConnectDaemon>>> =
        OnceLock::new();
    DAEMONS.get_or_init(parking_lot::Mutex::default)
}

fn release_daemon_key(key: &Path, lease_id: u64) -> Option<ActiveConnectDaemon> {
    let mut daemons = active_daemons().lock();
    let entry = daemons.get_mut(key)?;
    let pos = entry.leases.iter().position(|(id, _)| *id == lease_id)?;
    entry.leases.remove(pos);
    if let Some(&(_, next_port)) = entry.leases.first() {
        if pos == 0 {
            runtime_for_dir(key).local_port.store(next_port, Ordering::Relaxed);
            let moved = entry.port_tx.send_if_modified(|port| {
                let changed = *port != next_port;
                *port = next_port;
                changed
            });
            if moved {
                log::info!("Troupe Connect relay moving to remaining listener port {next_port}");
            }
        }
        return None;
    }
    let mut entry = daemons.remove(key)?;
    let rt = runtime_for_dir(key);
    rt.relay_connected.store(false, Ordering::Relaxed);
    rt.local_port.store(0, Ordering::Relaxed);
    if let Some(tx) = entry.stop_tx.take() {
        tx.send_replace(true);
    }
    Some(entry)
}

pub struct ConnectDaemonLease {
    key: Option<PathBuf>,
    id: u64,
}

static NEXT_LEASE_ID: AtomicU64 = AtomicU64::new(1);

impl ConnectDaemonLease {
    pub fn start(
        state_dir: &Path,
        local_addr: SocketAddr,
        registry: Arc<ProjectRegistry>,
    ) -> Self {
        Self::start_with(state_dir, local_addr, registry, RELAY_KEEPALIVE)
    }

    pub(crate) fn start_with(
        state_dir: &Path,
        local_addr: SocketAddr,
        registry: Arc<ProjectRegistry>,
        keepalive: RelayKeepalive,
    ) -> Self {
        let id = NEXT_LEASE_ID.fetch_add(1, Ordering::Relaxed);
        if state_dir.as_os_str().is_empty() {
            return Self { key: None, id };
        }
        let key = normalized_key(state_dir);
        let mut daemons = active_daemons().lock();
        if let Some(entry) = daemons.get_mut(&key) {
            entry.leases.push((id, local_addr.port()));
            return Self { key: Some(key), id };
        }
        let rt = runtime_for_dir(&key);
        rt.local_port.store(local_addr.port(), Ordering::Relaxed);

        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let (port_tx, port_rx) = tokio::sync::watch::channel(local_addr.port());
        let dir_for_task = key.clone();
        let join = tokio::spawn(async move {
            run_daemon_loop(dir_for_task, port_rx, registry, stop_rx, keepalive).await;
        });
        daemons.insert(
            key.clone(),
            ActiveConnectDaemon {
                leases: vec![(id, local_addr.port())],
                port_tx,
                stop_tx: Some(stop_tx),
                join: Some(join),
            },
        );
        Self { key: Some(key), id }
    }

    pub async fn stop(mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        if let Some(mut entry) = release_daemon_key(&key, self.id) {
            if let Some(mut join) = entry.join.take() {
                if tokio::time::timeout(Duration::from_secs(3), &mut join)
                    .await
                    .is_err()
                {
                    join.abort();
                    let _ = join.await;
                }
            }
        }
    }
}

impl Drop for ConnectDaemonLease {
    fn drop(&mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        if let Some(mut entry) = release_daemon_key(&key, self.id) {
            if let Some(join) = entry.join.take() {
                join.abort();
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn active_daemon_refs_for_test(state_dir: &Path) -> usize {
    let key = normalized_key(state_dir);
    active_daemons().lock().get(&key).map_or(0, |e| e.leases.len())
}

/// The settings a live relay session depends on. Display name, workspace root
/// and `e2ee_only` are read per heartbeat or per request (`evaluate_http_gate`),
/// so changing them keeps the session open.
#[derive(PartialEq, Eq)]
struct LinkFingerprint {
    linked: bool,
    connect_url: String,
    host_link_token: Option<String>,
}

impl LinkFingerprint {
    fn from_cfg(cfg: &ConnectConfigFile) -> Self {
        Self {
            linked: cfg.linked,
            connect_url: cfg.connect_url.clone(),
            host_link_token: cfg.host_link_token.clone(),
        }
    }
}

enum RelayExit {
    Closed,
    ConfigChanged,
}

async fn wait_stopped(stop_rx: &mut tokio::sync::watch::Receiver<bool>) {
    if *stop_rx.borrow() {
        return;
    }
    let _ = stop_rx.changed().await;
}

async fn run_daemon_loop(
    state_dir: PathBuf,
    mut port_rx: tokio::sync::watch::Receiver<u16>,
    registry: Arc<ProjectRegistry>,
    mut stop_rx: tokio::sync::watch::Receiver<bool>,
    keepalive: RelayKeepalive,
) {
    let rt = runtime_for_dir(&state_dir);
    let mut wake_rx = rt.wake.subscribe();
    let mut pending_transient_streak: usize = 0;
    let mut next_pending_poll_at = tokio::time::Instant::now();
    let mut next_unlink_retry_at = tokio::time::Instant::now();

    loop {
        if *stop_rx.borrow() {
            break;
        }
        let _ = wake_rx.borrow_and_update();
        let cfg = ConnectConfigFile::load_or_default(&state_dir);
        *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&cfg);

        if !cfg.linked || cfg.host_link_token.is_none() {
            rt.relay_connected.store(false, Ordering::Relaxed);
            if cfg.has_pending_unlink() && tokio::time::Instant::now() >= next_unlink_retry_at {
                tokio::select! {
                    _ = wait_stopped(&mut stop_rx) => break,
                    done = retry_pending_unlink(&state_dir) => if !done {
                        next_unlink_retry_at = tokio::time::Instant::now() + PENDING_UNLINK_RETRY;
                    },
                }
            }
            if let Some(pending) = PendingHeadlessRequest::load(&state_dir) {
                if now_ms() >= pending.expires_at_ms {
                    clear_pending_headless_if_matching(&state_dir, &pending.request_id);
                    pending_transient_streak = 0;
                } else if tokio::time::Instant::now() >= next_pending_poll_at {
                    let poll_fut = poll_headless_link_once(
                        &state_dir,
                        &pending.connect_url,
                        &pending.request_id,
                        pending.display_name.as_deref(),
                    );
                    tokio::select! {
                        _ = wait_stopped(&mut stop_rx) => break,
                        res = poll_fut => match res {
                            Ok(Some(_)) => {
                                pending_transient_streak = 0;
                                continue;
                            }
                            Ok(None) => {
                                pending_transient_streak = 0;
                                next_pending_poll_at = tokio::time::Instant::now() + CLI_POLL_INTERVAL;
                            }
                            Err((code, _)) if code == "CONNECT_TRANSIENT" => {
                                pending_transient_streak = pending_transient_streak.saturating_add(1);
                                let secs = TRANSIENT_POLL_BACKOFF_SECS[(pending_transient_streak - 1)
                                    .min(TRANSIENT_POLL_BACKOFF_SECS.len() - 1)];
                                next_pending_poll_at =
                                    tokio::time::Instant::now() + Duration::from_secs(secs);
                            }
                            Err(_) => {
                                pending_transient_streak = 0;
                            }
                        }
                    }
                }
            } else {
                pending_transient_streak = 0;
            }
            tokio::select! {
                _ = wait_stopped(&mut stop_rx) => break,
                _ = wake_rx.changed() => continue,
                _ = tokio::time::sleep(CLI_POLL_INTERVAL) => continue,
            }
        }

        if cfg.has_pending_unlink() && tokio::time::Instant::now() >= next_unlink_retry_at {
            next_unlink_retry_at = tokio::time::Instant::now() + PENDING_UNLINK_RETRY;
            let dir = state_dir.clone();
            tokio::spawn(async move {
                retry_pending_unlink(&dir).await;
            });
        }

        tokio::select! {
            _ = wait_stopped(&mut stop_rx) => {
                rt.relay_connected.store(false, Ordering::Relaxed);
                break;
            }
            _ = wake_rx.changed() => {
                rt.relay_connected.store(false, Ordering::Relaxed);
                continue;
            }
            _ = send_heartbeat(&state_dir, Some(&registry)) => {}
        }

        let health = *rt.link_health.lock();
        if let LinkHealth::Lost { failed_beats } = health {
            rt.relay_connected.store(false, Ordering::Relaxed);
            let wait = link_lost_retry_delay(failed_beats);
            tokio::select! {
                _ = wait_stopped(&mut stop_rx) => break,
                _ = wake_rx.changed() => continue,
                _ = tokio::time::sleep(wait) => continue,
            }
        }

        let cfg = ConnectConfigFile::load_or_default(&state_dir);
        *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&cfg);
        if !cfg.linked || cfg.host_link_token.is_none() {
            continue;
        }

        let local_port = *port_rx.borrow_and_update();
        let session_fp = LinkFingerprint::from_cfg(&cfg);
        let session_fut = run_relay_session(&state_dir, &cfg, local_port, &registry, keepalive);
        tokio::pin!(session_fut);
        let outcome = loop {
            tokio::select! {
                _ = wait_stopped(&mut stop_rx) => break None,
                _ = port_rx.changed() => {
                    log::info!("Troupe Connect relay listener changed; retiring the session");
                    break Some(Ok(RelayExit::ConfigChanged));
                }
                _ = wake_rx.changed() => {
                    let latest = ConnectConfigFile::load_or_default(&state_dir);
                    *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&latest);
                    if LinkFingerprint::from_cfg(&latest) != session_fp {
                        break Some(Ok(RelayExit::ConfigChanged));
                    }
                }
                outcome = &mut session_fut => break Some(outcome),
            }
        };
        let was_connected = rt.relay_connected.swap(false, Ordering::Relaxed);
        match outcome {
            None => break,
            Some(Ok(RelayExit::ConfigChanged)) => {
                log::info!("Troupe Connect link changed; reconnecting the relay");
                continue;
            }
            Some(Ok(RelayExit::Closed)) => {
                log::warn!(
                    "Troupe Connect closed the relay; reconnecting in {}s",
                    RECONNECT_BACKOFF.as_secs()
                );
            }
            Some(Err(err)) if was_connected => {
                log::warn!(
                    "Troupe Connect relay lost: {err}; reconnecting in {}s",
                    RECONNECT_BACKOFF.as_secs()
                );
                *rt.last_error.lock() = Some(err);
            }
            Some(Err(err)) => record_relay_error(&state_dir, err),
        }
        tokio::select! {
            _ = wait_stopped(&mut stop_rx) => break,
            _ = wake_rx.changed() => continue,
            _ = tokio::time::sleep(RECONNECT_BACKOFF) => {}
        }
    }
}

fn to_ws_origin(http_origin: &str) -> Result<String, String> {
    if let Some(rest) = http_origin.strip_prefix("https://") {
        Ok(format!("wss://{rest}"))
    } else if let Some(rest) = http_origin.strip_prefix("http://") {
        Ok(format!("ws://{rest}"))
    } else {
        Err("unsupported connect_url scheme".to_string())
    }
}

#[derive(Clone, Copy)]
enum HttpGate {
    Allow,
    E2eeOnly,
    Unavailable,
}

fn evaluate_http_gate(state_dir: &Path, path: &str) -> HttpGate {
    if path == "/health" {
        return HttpGate::Allow;
    }
    match ConnectConfigFile::load(state_dir) {
        Ok(Some(c)) if c.linked && !c.e2ee_only => HttpGate::Allow,
        Ok(Some(c)) if c.e2ee_only => HttpGate::E2eeOnly,
        _ => HttpGate::Unavailable,
    }
}

async fn run_relay_session(
    state_dir: &Path,
    cfg: &ConnectConfigFile,
    local_port: u16,
    registry: &Arc<ProjectRegistry>,
    keepalive: RelayKeepalive,
) -> Result<RelayExit, String> {
    let initial_fp = LinkFingerprint::from_cfg(cfg);
    let host = HostIdentity::load_or_create(
        state_dir,
        &crate::remote::connect_service::default_host_display_name(),
    )
    .map_err(|_| "cannot load host identity".to_string())?;
    let ts = now_ms();
    let sig = sign_relay_host_auth(&host, ts)?;
    let ws_base = to_ws_origin(cfg.connect_url.trim_end_matches('/'))?;
    let relay_ws_url = format!(
        "{ws_base}/v1/relay/{}/host?ts={ts}&sig={}",
        urlencoding_simple(&host.id),
        urlencoding_simple(&sig)
    );

    let ws = connect_ws(&relay_ws_url, &[]).await?;
    let rt = runtime_for_dir(state_dir);
    rt.relay_connected.store(true, Ordering::Relaxed);
    *rt.last_error.lock() = None;
    log::info!("Troupe Connect relay connected");

    let (mut relay_sink, mut relay_stream) = ws.split();
    let (outbox, mut out_rx) = RelayOutbox::new(RELAY_OUT_BUDGET_BYTES, OUT_ENQUEUE_TIMEOUT);
    let mut channels: HashMap<String, ChannelInbox> = HashMap::new();
    let http_client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;

    let start_hb = tokio::time::Instant::now() + HEARTBEAT_INTERVAL;
    let mut hb_ticker = tokio::time::interval_at(start_hb, HEARTBEAT_INTERVAL);
    hb_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut hb_task = AbortOnDrop(None);

    let start_poll = tokio::time::Instant::now() + CLI_POLL_INTERVAL;
    let mut cli_poll = tokio::time::interval_at(start_poll, CLI_POLL_INTERVAL);
    cli_poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let mut ping = tokio::time::interval_at(
        tokio::time::Instant::now() + keepalive.ping_every,
        keepalive.ping_every,
    );
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let silence = tokio::time::sleep(keepalive.idle_timeout);
    tokio::pin!(silence);

    loop {
        tokio::select! {
            () = &mut silence => {
                return Err(format!(
                    "no frame from Troupe Connect for {:?}; relay socket presumed dead",
                    keepalive.idle_timeout
                ));
            }
            _ = ping.tick() => {
                let payload = crate::web::keepalive::PING_PAYLOAD.to_vec();
                let sent = tokio::time::timeout(RELAY_WRITE_TIMEOUT, relay_sink.send(WsMessage::Ping(payload.into()))).await;
                if !matches!(sent, Ok(Ok(()))) {
                    return Err("relay socket ping failed or timed out".into());
                }
            }
            _ = hb_ticker.tick() => {
                if hb_task.0.as_ref().is_none_or(JoinHandle::is_finished) {
                    let (dir_hb, reg_hb) = (state_dir.to_path_buf(), Arc::clone(registry));
                    hb_task.0 = Some(tokio::spawn(async move {
                        let _ = send_heartbeat(&dir_hb, Some(&reg_hb)).await;
                    }));
                }
            }
            _ = cli_poll.tick() => {
                prune_ended_channels(&mut channels);
                let latest = ConnectConfigFile::load_or_default(state_dir);
                *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&latest);
                if LinkFingerprint::from_cfg(&latest) != initial_fp {
                    let _ = tokio::time::timeout(RELAY_WRITE_TIMEOUT, relay_sink.send(WsMessage::Close(None))).await;
                    return Ok(RelayExit::ConfigChanged);
                }
            }
            Some(queued) = out_rx.recv() => {
                let sent = tokio::time::timeout(RELAY_WRITE_TIMEOUT, relay_sink.send(WsMessage::Text(queued.item.into()))).await;
                if !matches!(sent, Ok(Ok(()))) {
                    log::warn!("Troupe Connect relay write failed or timed out; reconnecting");
                    return Err("relay socket write failed or timed out".into());
                }
            }
            incoming = relay_stream.next() => {
                let Some(Ok(msg)) = incoming else {
                    return Err("relay socket closed".into());
                };
                silence.as_mut().reset(tokio::time::Instant::now() + keepalive.idle_timeout);
                match msg {
                    WsMessage::Text(text) => {
                        let Ok(frame) = serde_json::from_str::<ControlFrame>(&text) else { continue };
                        match frame {
                            ControlFrame::WsOpen { channel_id, target } => {
                                let subpath = match target.as_str() {
                                    "/terminal/ws" | "terminal_ws" => "/terminal/ws",
                                    _ => "/ws",
                                };
                                let pruned = prune_ended_channels(&mut channels);
                                if pruned > 0 {
                                    log::debug!("Troupe Connect relay dropped {pruned} ended channel(s)");
                                }
                                let (inbox, ch_rx) = ChannelInbox::new(CHANNEL_IN_BUDGET_BYTES);
                                channels.insert(channel_id.clone(), inbox);
                                let (host_c, out_c) = (host.clone(), outbox.clone());
                                tokio::spawn(run_e2ee_ws_channel(channel_id, local_port, subpath, host_c, ch_rx, out_c, RELAY_AUTH_DEADLINE));
                            }
                            ControlFrame::WsFrame { channel_id, data, .. } => {
                                if channels.get(&channel_id).is_some_and(|inbox| !inbox.try_push(data)) {
                                    log::warn!("Troupe Connect relay channel ended or overran its inbound budget; closing it");
                                    channels.remove(&channel_id);
                                }
                            }
                            ControlFrame::WsClose { channel_id } => { channels.remove(&channel_id); }
                            ControlFrame::HttpReq { req_id, method, path, headers, body_b64 } => {
                                let gate = evaluate_http_gate(state_dir, &path);
                                let (client_c, out_c) = (http_client.clone(), outbox.clone());
                                tokio::spawn(async move {
                                    let res = forward_local_http(&client_c, local_port, gate, req_id, &method, &path, headers, &body_b64).await;
                                    send_frame(&out_c, &res).await;
                                });
                            }
                            ControlFrame::HttpRes { .. } => {}
                        }
                    }
                    WsMessage::Ping(payload) => {
                        let sent = tokio::time::timeout(RELAY_WRITE_TIMEOUT, relay_sink.send(WsMessage::Pong(payload))).await;
                        if !matches!(sent, Ok(Ok(()))) {
                            return Err("relay socket pong failed or timed out".into());
                        }
                    }
                    WsMessage::Close(_) => return Ok(RelayExit::Closed),
                    _ => {}
                }
            }
        }
    }
}

async fn send_frame(out: &RelayOutbox, frame: &ControlFrame) -> bool {
    match serde_json::to_string(frame) {
        Ok(json) => out.send(json).await,
        Err(_) => false,
    }
}

async fn send_ws_data(out: &RelayOutbox, channel_id: &str, data: String) -> bool {
    let frame = ControlFrame::WsFrame {
        channel_id: channel_id.to_string(),
        data,
        binary: false,
    };
    send_frame(out, &frame).await
}

async fn send_ws_close(out: &RelayOutbox, channel_id: String) {
    send_frame(out, &ControlFrame::WsClose { channel_id }).await;
}

/// How long the bridge waits to hand the local socket its close frame once the
/// auth deadline has already passed.
const RELAY_CLOSE_GRACE: Duration = Duration::from_secs(1);

/// Runs `send` to completion once the channel is authenticated; before that,
/// only until `deadline` (`None` when the deadline wins). #2844 review.
async fn until_authenticated<T>(
    authenticated: bool,
    deadline: tokio::time::Instant,
    send: impl std::future::Future<Output = T>,
) -> Option<T> {
    if authenticated {
        Some(send.await)
    } else {
        tokio::time::timeout_at(deadline, send).await.ok()
    }
}

async fn run_e2ee_ws_channel(
    channel_id: String,
    local_port: u16,
    subpath: &'static str,
    host: HostIdentity,
    mut from_relay_rx: BudgetedRx,
    to_relay_tx: RelayOutbox,
    auth_deadline: Duration,
) {
    // #2844 review: a channel that has not authenticated by this instant is closed,
    // so idle unauthenticated channels cannot hold the host's relay budget.
    let deadline = tokio::time::Instant::now() + auth_deadline;
    let mut auth = RelayAuthWatch::default();
    let local_url = format!("ws://127.0.0.1:{local_port}{subpath}");
    // The tag gives relay pairing attempts their own rate budget (`relay_channel_tag`).
    // #2844 review: without a tag the local socket would count against the
    // loopback and LAN/tunnel budgets, so the channel is closed instead.
    let Some(tag) = relay_channel_tag::header_value(&channel_id) else {
        log::warn!("Troupe Connect relay channel closed: its channel tag is unavailable");
        send_ws_close(&to_relay_tx, channel_id).await;
        return;
    };
    let headers: Vec<(&'static str, &str)> = vec![
        ("x-forwarded-for", RELAY_FORWARDED_IP),
        (relay_channel_tag::RELAY_CHANNEL_HEADER, tag.as_str()),
    ];
    let Ok(local_ws) = connect_ws(&local_url, &headers).await
    else {
        send_ws_close(&to_relay_tx, channel_id).await;
        return;
    };
    let Ok((pending, hello)) = HostE2eePending::start(&host, &channel_id) else {
        send_ws_close(&to_relay_tx, channel_id).await;
        return;
    };
    let Ok(hello_json) = serde_json::to_string(&hello) else {
        return;
    };
    if !send_ws_data(&to_relay_tx, &channel_id, hello_json).await {
        return;
    }

    let handshake_until = deadline.min(tokio::time::Instant::now() + Duration::from_secs(10));
    let Some(first_msg) = tokio::time::timeout_at(handshake_until, from_relay_rx.recv())
        .await
        .ok()
        .flatten()
    else {
        send_ws_close(&to_relay_tx, channel_id).await;
        return;
    };
    let Ok(client_frame) = serde_json::from_str::<E2eeClientFrame>(&first_msg.item) else {
        log::warn!("Relay client refused: invalid E2EE handshake frame");
        send_ws_close(&to_relay_tx, channel_id).await;
        return;
    };
    let Ok(mut cipher) = pending.complete(&client_frame) else {
        log::warn!("Relay client refused: E2EE key agreement failed");
        send_ws_close(&to_relay_tx, channel_id).await;
        return;
    };

    let (mut local_sink, mut local_stream) = local_ws.split();
    loop {
        // #2844 review: until the channel authenticates, every send in this
        // loop is bounded by the auth deadline, so a peer that stops reading
        // cannot hold the channel open past it.
        let authenticated = auth.authenticated();
        tokio::select! {
            () = tokio::time::sleep_until(deadline), if !authenticated => {
                log::warn!("Troupe Connect relay channel closed: not authenticated within {}s", auth_deadline.as_secs());
                let _ = tokio::time::timeout(
                    RELAY_CLOSE_GRACE,
                    local_sink.send(WsMessage::Close(None)),
                )
                .await;
                break;
            }
            from_client = from_relay_rx.recv() => {
                let Some(encrypted) = from_client else {
                    let close = local_sink.send(WsMessage::Close(None));
                    let _ = until_authenticated(authenticated, deadline, close).await;
                    break;
                };
                match cipher.open_text(&encrypted.item) {
                    Ok(pt) => {
                        auth.observe_client(&pt);
                        let send = local_sink.send(WsMessage::Text(pt.into()));
                        if !matches!(until_authenticated(authenticated, deadline, send).await, Some(Ok(()))) {
                            break;
                        }
                    }
                    Err(err) => {
                        log::warn!("Relay E2EE decrypt failed ({err}); closing channel");
                        break;
                    }
                }
            }
            from_local = local_stream.next() => {
                let Some(Ok(msg)) = from_local else {
                    break;
                };
                let text = match msg {
                    WsMessage::Text(text) => {
                        if auth.observe_host(&text) {
                            log::info!("Troupe Connect relay channel authenticated");
                        }
                        text.to_string()
                    }
                    WsMessage::Binary(bin) => format!("__bin__:{}", B64.encode(&bin)),
                    WsMessage::Close(_) => break,
                    _ => continue,
                };
                let Ok(sealed) = cipher.seal_text(&text) else { break };
                let send = send_ws_data(&to_relay_tx, &channel_id, sealed);
                // #2844 review: read after `observe_host`, so the reply that
                // authenticates the channel is not held to the pre-auth deadline.
                if until_authenticated(auth.authenticated(), deadline, send).await != Some(true) {
                    break;
                }
            }
        }
    }
    send_ws_close(&to_relay_tx, channel_id).await;
}

fn json_http_res(req_id: String, status: u16, body: &[u8]) -> ControlFrame {
    let mut headers = HashMap::new();
    headers.insert("content-type".into(), "application/json".into());
    ControlFrame::HttpRes {
        req_id,
        status,
        headers,
        body_b64: B64.encode(body),
    }
}

fn empty_http_res(req_id: String, status: u16) -> ControlFrame {
    ControlFrame::HttpRes {
        req_id,
        status,
        headers: HashMap::new(),
        body_b64: String::new(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn forward_local_http(
    client: &reqwest::Client,
    local_port: u16,
    gate: HttpGate,
    req_id: String,
    method: &str,
    path: &str,
    headers: HashMap<String, String>,
    body_b64: &str,
) -> ControlFrame {
    match gate {
        HttpGate::Allow => {}
        HttpGate::E2eeOnly => {
            return json_http_res(
                req_id,
                403,
                br#"{"success":false,"code":"E2EE_ONLY","error":"End-to-end encrypted relay mode is enabled on this host"}"#,
            );
        }
        HttpGate::Unavailable => {
            return json_http_res(
                req_id,
                503,
                br#"{"success":false,"code":"E2EE_GATE_UNAVAILABLE","error":"Host Troupe Connect configuration is unavailable or unlinked"}"#,
            );
        }
    }

    let safe_path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    let target_url = format!("http://127.0.0.1:{local_port}{safe_path}");
    let Ok(http_method) = reqwest::Method::from_bytes(method.as_bytes()) else {
        return empty_http_res(req_id, 400);
    };
    let body_bytes = if body_b64.is_empty() {
        Vec::new()
    } else {
        let Ok(decoded) = B64.decode(body_b64.as_bytes()) else {
            return empty_http_res(req_id, 400);
        };
        decoded
    };

    let mut builder = client.request(http_method, &target_url);
    for (k, v) in headers {
        let lower = k.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "origin" | "connection" | "content-length" | "accept-encoding"
                | "x-forwarded-for" | "x-real-ip" | "cf-connecting-ip"
        ) {
            continue;
        }
        builder = builder.header(k, v);
    }
    builder = builder.header("x-forwarded-for", RELAY_FORWARDED_IP);
    if !body_bytes.is_empty() {
        builder = builder.body(body_bytes);
    }

    match builder.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let mut out_headers = HashMap::new();
            for (k, v) in resp.headers() {
                let lower = k.as_str().to_ascii_lowercase();
                if matches!(lower.as_str(), "transfer-encoding" | "connection" | "content-length") {
                    continue;
                }
                if let Ok(val) = v.to_str() {
                    out_headers.insert(k.as_str().to_string(), val.to_string());
                }
            }
            let Ok(bytes) = resp.bytes().await else {
                return empty_http_res(req_id, 502);
            };
            ControlFrame::HttpRes {
                req_id,
                status,
                headers: out_headers,
                body_b64: B64.encode(&bytes),
            }
        }
        Err(_) => empty_http_res(req_id, 502),
    }
}

fn urlencoding_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
#[path = "connect_relay_tests.rs"]
mod tests;
