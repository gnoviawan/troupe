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
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::{
    tungstenite::{client::IntoClientRequest, http::HeaderValue, Message as WsMessage},
    WebSocketStream,
};

use crate::remote::connect_service::{
    allowed_app_origins_for_config, clear_pending_headless_if_matching, normalized_key, now_ms,
    poll_headless_link_once, retry_pending_unlink, runtime_for_dir, send_heartbeat,
    sign_relay_host_auth,
};
use crate::remote::e2ee::{E2eeClientFrame, HostE2eePending};
use crate::web::auth::{
    connect_grant::{ConnectConfigFile, PendingHeadlessRequest},
    identity::HostIdentity,
};
use crate::web::project_registry::ProjectRegistry;

const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);
const RECONNECT_BACKOFF: Duration = Duration::from_secs(2);
const CLI_POLL_INTERVAL: Duration = Duration::from_secs(2);
const TRANSIENT_POLL_BACKOFF_SECS: &[u64] = &[2, 4, 8, 15];
const RELAY_FORWARDED_IP: &str = "203.0.113.1";
const RELAY_WRITE_TIMEOUT: Duration = Duration::from_secs(15);
const PENDING_UNLINK_RETRY: Duration = Duration::from_secs(60);

struct AbortOnDrop(Option<JoinHandle<()>>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}

pub(crate) enum MaybeTls {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for MaybeTls {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for MaybeTls {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_flush(cx),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

fn tls_connector() -> &'static tokio_rustls::TlsConnector {
    static CONNECTOR: OnceLock<tokio_rustls::TlsConnector> = OnceLock::new();
    CONNECTOR.get_or_init(|| {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("TLS 1.2/1.3 supported")
            .with_root_certificates(roots)
            .with_no_client_auth();
        tokio_rustls::TlsConnector::from(Arc::new(cfg))
    })
}

pub(crate) async fn connect_ws(
    ws_url: &str,
    extra_headers: &[(&'static str, &str)],
) -> Result<WebSocketStream<MaybeTls>, String> {
    let parsed = url::Url::parse(ws_url).map_err(|e| format!("invalid ws url: {e}"))?;
    let raw_host = parsed.host_str().ok_or_else(|| "missing host in ws url".to_string())?;
    let dial_host = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw_host)
        .to_string();
    let is_tls = match parsed.scheme() {
        "wss" => true,
        "ws" => false,
        s => return Err(format!("unsupported ws scheme: {s}")),
    };
    let port = parsed.port().unwrap_or(if is_tls { 443 } else { 80 });

    let tcp = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect((dial_host.as_str(), port)))
        .await
        .map_err(|_| "ws tcp connect timed out".to_string())?
        .map_err(|e| format!("ws tcp connect failed: {e}"))?;
    let _ = tcp.set_nodelay(true);

    let stream = if is_tls {
        let server_name = rustls_pki_types::ServerName::try_from(dial_host)
            .map_err(|_| "invalid TLS server name".to_string())?;
        let tls = tokio::time::timeout(Duration::from_secs(10), tls_connector().connect(server_name, tcp))
            .await
            .map_err(|_| "ws TLS handshake timed out".to_string())?
            .map_err(|e| format!("ws TLS handshake failed: {e}"))?;
        MaybeTls::Tls(Box::new(tls))
    } else {
        MaybeTls::Plain(tcp)
    };

    let mut req = ws_url.into_client_request().map_err(|e| format!("ws request build failed: {e}"))?;
    for (k, v) in extra_headers {
        let hv = HeaderValue::from_str(v).map_err(|_| "invalid ws header value".to_string())?;
        req.headers_mut().insert(*k, hv);
    }

    let (ws, _) = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::client_async(req, stream))
        .await
        .map_err(|_| "ws upgrade timed out".to_string())?
        .map_err(|e| format!("ws upgrade failed: {e}"))?;
    Ok(ws)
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
    refs: usize,
    stop_tx: Option<tokio::sync::watch::Sender<bool>>,
    join: Option<JoinHandle<()>>,
}

fn active_daemons() -> &'static parking_lot::Mutex<HashMap<PathBuf, ActiveConnectDaemon>> {
    static DAEMONS: OnceLock<parking_lot::Mutex<HashMap<PathBuf, ActiveConnectDaemon>>> =
        OnceLock::new();
    DAEMONS.get_or_init(parking_lot::Mutex::default)
}

fn release_daemon_key(key: &Path) -> Option<ActiveConnectDaemon> {
    let mut daemons = active_daemons().lock();
    let entry = daemons.get_mut(key)?;
    if entry.refs > 1 {
        entry.refs -= 1;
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
}

impl ConnectDaemonLease {
    pub fn start(
        state_dir: &Path,
        local_addr: SocketAddr,
        registry: Arc<ProjectRegistry>,
    ) -> Self {
        if state_dir.as_os_str().is_empty() {
            return Self { key: None };
        }
        let key = normalized_key(state_dir);
        let mut daemons = active_daemons().lock();
        if let Some(entry) = daemons.get_mut(&key) {
            entry.refs += 1;
            return Self { key: Some(key) };
        }
        let rt = runtime_for_dir(&key);
        rt.local_port.store(local_addr.port(), Ordering::Relaxed);

        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let dir_for_task = key.clone();
        let join = tokio::spawn(async move {
            run_daemon_loop(dir_for_task, local_addr.port(), registry, stop_rx).await;
        });
        daemons.insert(
            key.clone(),
            ActiveConnectDaemon {
                refs: 1,
                stop_tx: Some(stop_tx),
                join: Some(join),
            },
        );
        Self { key: Some(key) }
    }

    pub async fn stop(mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        if let Some(mut entry) = release_daemon_key(&key) {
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
        if let Some(mut entry) = release_daemon_key(&key) {
            if let Some(join) = entry.join.take() {
                join.abort();
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn active_daemon_refs_for_test(state_dir: &Path) -> usize {
    let key = normalized_key(state_dir);
    active_daemons().lock().get(&key).map_or(0, |e| e.refs)
}

#[derive(PartialEq, Eq)]
struct LinkFingerprint {
    linked: bool,
    connect_url: String,
    host_link_token: Option<String>,
    e2ee_only: bool,
}

impl LinkFingerprint {
    fn from_cfg(cfg: &ConnectConfigFile) -> Self {
        Self {
            linked: cfg.linked,
            connect_url: cfg.connect_url.clone(),
            host_link_token: cfg.host_link_token.clone(),
            e2ee_only: cfg.e2ee_only,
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
    local_port: u16,
    registry: Arc<ProjectRegistry>,
    mut stop_rx: tokio::sync::watch::Receiver<bool>,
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
            if cfg.pending_unlink.is_some() && tokio::time::Instant::now() >= next_unlink_retry_at {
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

        let cfg = ConnectConfigFile::load_or_default(&state_dir);
        *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&cfg);
        if !cfg.linked || cfg.host_link_token.is_none() {
            continue;
        }

        let session_fut = run_relay_session(&state_dir, &cfg, local_port, &registry);
        tokio::select! {
            _ = wait_stopped(&mut stop_rx) => {
                rt.relay_connected.store(false, Ordering::Relaxed);
                break;
            }
            _ = wake_rx.changed() => {
                rt.relay_connected.store(false, Ordering::Relaxed);
                continue;
            }
            outcome = session_fut => {
                rt.relay_connected.store(false, Ordering::Relaxed);
                match outcome {
                    Ok(RelayExit::ConfigChanged) => continue,
                    Ok(RelayExit::Closed) => {}
                    Err(err) => {
                        *rt.last_error.lock() = Some(err);
                    }
                }
                tokio::select! {
                    _ = wait_stopped(&mut stop_rx) => break,
                    _ = wake_rx.changed() => continue,
                    _ = tokio::time::sleep(RECONNECT_BACKOFF) => {}
                }
            }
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
    log::info!("Troupe Connect outbound E2EE relay connected");

    let (mut relay_sink, mut relay_stream) = ws.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<ControlFrame>();
    let mut channels: HashMap<String, mpsc::UnboundedSender<String>> = HashMap::new();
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

    loop {
        tokio::select! {
            _ = hb_ticker.tick() => {
                if hb_task.0.as_ref().is_none_or(JoinHandle::is_finished) {
                    let (dir_hb, reg_hb) = (state_dir.to_path_buf(), Arc::clone(registry));
                    hb_task.0 = Some(tokio::spawn(async move {
                        let _ = send_heartbeat(&dir_hb, Some(&reg_hb)).await;
                    }));
                }
            }
            _ = cli_poll.tick() => {
                let latest = ConnectConfigFile::load_or_default(state_dir);
                *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&latest);
                if LinkFingerprint::from_cfg(&latest) != initial_fp {
                    let _ = tokio::time::timeout(RELAY_WRITE_TIMEOUT, relay_sink.send(WsMessage::Close(None))).await;
                    return Ok(RelayExit::ConfigChanged);
                }
            }
            Some(frame) = out_rx.recv() => {
                if let Ok(json) = serde_json::to_string(&frame) {
                    let sent = tokio::time::timeout(RELAY_WRITE_TIMEOUT, relay_sink.send(WsMessage::Text(json.into()))).await;
                    if !matches!(sent, Ok(Ok(()))) {
                        log::warn!("Troupe Connect relay write failed or timed out; reconnecting");
                        return Err("relay socket write failed or timed out".into());
                    }
                }
            }
            incoming = relay_stream.next() => {
                let Some(Ok(msg)) = incoming else {
                    return Err("relay socket closed".into());
                };
                match msg {
                    WsMessage::Text(text) => {
                        let Ok(frame) = serde_json::from_str::<ControlFrame>(&text) else { continue };
                        match frame {
                            ControlFrame::WsOpen { channel_id, target } => {
                                let subpath = match target.as_str() {
                                    "/terminal/ws" | "terminal_ws" => "/terminal/ws",
                                    _ => "/ws",
                                };
                                let (ch_tx, ch_rx) = mpsc::unbounded_channel::<String>();
                                channels.insert(channel_id.clone(), ch_tx);
                                let (host_c, out_c) = (host.clone(), out_tx.clone());
                                tokio::spawn(run_e2ee_ws_channel(channel_id, local_port, subpath, host_c, ch_rx, out_c));
                            }
                            ControlFrame::WsFrame { channel_id, data, .. } => {
                                if channels.get(&channel_id).is_some_and(|tx| tx.send(data).is_err()) {
                                    channels.remove(&channel_id);
                                }
                            }
                            ControlFrame::WsClose { channel_id } => { channels.remove(&channel_id); }
                            ControlFrame::HttpReq { req_id, method, path, headers, body_b64 } => {
                                let gate = evaluate_http_gate(state_dir, &path);
                                let (client_c, out_c) = (http_client.clone(), out_tx.clone());
                                tokio::spawn(async move {
                                    let res = forward_local_http(&client_c, local_port, gate, req_id, &method, &path, headers, &body_b64).await;
                                    let _ = out_c.send(res);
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

fn send_ws_data(
    tx: &mpsc::UnboundedSender<ControlFrame>,
    channel_id: &str,
    data: String,
) -> bool {
    tx.send(ControlFrame::WsFrame {
        channel_id: channel_id.to_string(),
        data,
        binary: false,
    })
    .is_ok()
}

async fn run_e2ee_ws_channel(
    channel_id: String,
    local_port: u16,
    subpath: &'static str,
    host: HostIdentity,
    mut from_relay_rx: mpsc::UnboundedReceiver<String>,
    to_relay_tx: mpsc::UnboundedSender<ControlFrame>,
) {
    let local_url = format!("ws://127.0.0.1:{local_port}{subpath}");
    let Ok(local_ws) = connect_ws(&local_url, &[("x-forwarded-for", RELAY_FORWARDED_IP)]).await
    else {
        let _ = to_relay_tx.send(ControlFrame::WsClose { channel_id });
        return;
    };
    let Ok((pending, hello)) = HostE2eePending::start(&host, &channel_id) else {
        let _ = to_relay_tx.send(ControlFrame::WsClose { channel_id });
        return;
    };
    let Ok(hello_json) = serde_json::to_string(&hello) else {
        return;
    };
    if !send_ws_data(&to_relay_tx, &channel_id, hello_json) {
        return;
    }

    let Some(first_msg) = tokio::time::timeout(Duration::from_secs(10), from_relay_rx.recv())
        .await
        .ok()
        .flatten()
    else {
        let _ = to_relay_tx.send(ControlFrame::WsClose { channel_id });
        return;
    };
    let Ok(client_frame) = serde_json::from_str::<E2eeClientFrame>(&first_msg) else {
        log::warn!("Relay client refused: invalid E2EE handshake frame");
        let _ = to_relay_tx.send(ControlFrame::WsClose { channel_id });
        return;
    };
    let Ok(mut cipher) = pending.complete(&client_frame) else {
        log::warn!("Relay client refused: E2EE key agreement failed");
        let _ = to_relay_tx.send(ControlFrame::WsClose { channel_id });
        return;
    };

    let (mut local_sink, mut local_stream) = local_ws.split();
    loop {
        tokio::select! {
            from_client = from_relay_rx.recv() => {
                let Some(encrypted) = from_client else {
                    let _ = local_sink.send(WsMessage::Close(None)).await;
                    break;
                };
                match cipher.open_text(&encrypted) {
                    Ok(pt) => {
                        if local_sink.send(WsMessage::Text(pt.into())).await.is_err() {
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
                match msg {
                    WsMessage::Text(text) => {
                        let Ok(sealed) = cipher.seal_text(&text) else { break };
                        if !send_ws_data(&to_relay_tx, &channel_id, sealed) { break; }
                    }
                    WsMessage::Binary(bin) => {
                        let b64_inner = format!("__bin__:{}", B64.encode(&bin));
                        let Ok(sealed) = cipher.seal_text(&b64_inner) else { break };
                        if !send_ws_data(&to_relay_tx, &channel_id, sealed) { break; }
                    }
                    WsMessage::Close(_) => break,
                    _ => {}
                }
            }
        }
    }
    let _ = to_relay_tx.send(ControlFrame::WsClose { channel_id });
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
