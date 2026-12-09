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
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::{
    tungstenite::{client::IntoClientRequest, http::HeaderValue, Message as WsMessage},
    WebSocketStream,
};

use crate::remote::connect_service::{
    now_ms, runtime_for_dir, send_heartbeat, sign_relay_host_auth,
};
use crate::remote::e2ee::{E2eeClientFrame, HostE2eePending};
use crate::web::auth::{connect_grant::ConnectConfigFile, identity::HostIdentity};
use crate::web::project_registry::ProjectRegistry;

const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);
const RECONNECT_BACKOFF: Duration = Duration::from_secs(2);
const RELAY_FORWARDED_IP: &str = "203.0.113.1";

pub(crate) enum MaybeTls {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for MaybeTls {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for MaybeTls {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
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
    let host = parsed
        .host_str()
        .ok_or_else(|| "missing host in ws url".to_string())?
        .to_string();
    let is_tls = match parsed.scheme() {
        "wss" => true,
        "ws" => false,
        s => return Err(format!("unsupported ws scheme: {s}")),
    };
    let port = parsed.port().unwrap_or(if is_tls { 443 } else { 80 });

    let tcp = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| "ws tcp connect timed out".to_string())?
        .map_err(|e| format!("ws tcp connect failed: {e}"))?;
    let _ = tcp.set_nodelay(true);

    let stream = if is_tls {
        let server_name = rustls_pki_types::ServerName::try_from(host.clone())
            .map_err(|_| "invalid TLS server name".to_string())?;
        let tls = tokio::time::timeout(
            Duration::from_secs(10),
            tls_connector().connect(server_name, tcp),
        )
        .await
        .map_err(|_| "ws TLS handshake timed out".to_string())?
        .map_err(|e| format!("ws TLS handshake failed: {e}"))?;
        MaybeTls::Tls(Box::new(tls))
    } else {
        MaybeTls::Plain(tcp)
    };

    let mut req = ws_url
        .into_client_request()
        .map_err(|e| format!("ws request build failed: {e}"))?;
    for (k, v) in extra_headers {
        let hv = HeaderValue::from_str(v).map_err(|_| "invalid ws header value".to_string())?;
        req.headers_mut().insert(*k, hv);
    }

    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::client_async(req, stream),
    )
    .await
    .map_err(|_| "ws upgrade timed out".to_string())?
    .map_err(|e| format!("ws upgrade failed: {e}"))?;
    Ok(ws)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ControlFrame {
    #[serde(rename_all = "camelCase")]
    WsOpen {
        channel_id: String,
        target: String,
    },
    #[serde(rename_all = "camelCase")]
    WsFrame {
        channel_id: String,
        data: String,
        #[serde(default)]
        binary: bool,
    },
    #[serde(rename_all = "camelCase")]
    WsClose {
        channel_id: String,
    },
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

pub struct ConnectDaemonLease {
    state_dir: PathBuf,
    stop_tx: Option<oneshot::Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl ConnectDaemonLease {
    pub fn start(
        state_dir: &Path,
        local_addr: SocketAddr,
        registry: Arc<ProjectRegistry>,
    ) -> Self {
        let dir = state_dir.to_path_buf();
        let rt = runtime_for_dir(&dir);
        rt.local_port.store(local_addr.port(), Ordering::Relaxed);

        let (stop_tx, stop_rx) = oneshot::channel();
        let dir_for_task = dir.clone();
        let join = tokio::spawn(async move {
            run_daemon_loop(dir_for_task, local_addr.port(), registry, stop_rx).await;
        });

        Self {
            state_dir: dir,
            stop_tx: Some(stop_tx),
            join: Some(join),
        }
    }

    pub async fn stop(mut self) {
        let rt = runtime_for_dir(&self.state_dir);
        rt.relay_connected.store(false, Ordering::Relaxed);
        rt.local_port.store(0, Ordering::Relaxed);
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(join) = self.join.take() {
            let _ = tokio::time::timeout(Duration::from_secs(3), join).await;
        }
    }
}

async fn run_daemon_loop(
    state_dir: PathBuf,
    local_port: u16,
    registry: Arc<ProjectRegistry>,
    mut stop_rx: oneshot::Receiver<()>,
) {
    let rt = runtime_for_dir(&state_dir);
    let wake = rt.wake.clone();

    loop {
        let cfg = ConnectConfigFile::load_or_default(&state_dir);
        if !cfg.linked || cfg.host_link_token.is_none() {
            rt.relay_connected.store(false, Ordering::Relaxed);
            tokio::select! {
                _ = &mut stop_rx => break,
                _ = wake.notified() => continue,
            }
        }

        let _ = send_heartbeat(&state_dir, Some(&registry)).await;

        let session_fut = run_relay_session(&state_dir, &cfg, local_port, &registry);
        tokio::select! {
            _ = &mut stop_rx => {
                rt.relay_connected.store(false, Ordering::Relaxed);
                break;
            }
            _ = wake.notified() => {
                rt.relay_connected.store(false, Ordering::Relaxed);
                continue;
            }
            outcome = session_fut => {
                rt.relay_connected.store(false, Ordering::Relaxed);
                if let Err(err) = outcome {
                    *rt.last_error.lock() = Some(err);
                }
                tokio::select! {
                    _ = &mut stop_rx => break,
                    _ = wake.notified() => continue,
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

async fn run_relay_session(
    state_dir: &Path,
    cfg: &ConnectConfigFile,
    local_port: u16,
    registry: &Arc<ProjectRegistry>,
) -> Result<(), String> {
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
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;

    let mut hb_ticker = tokio::time::interval(HEARTBEAT_INTERVAL);
    hb_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = hb_ticker.tick() => {
                let _ = send_heartbeat(state_dir, Some(registry)).await;
            }
            Some(frame) = out_rx.recv() => {
                if let Ok(json) = serde_json::to_string(&frame) {
                    if relay_sink.send(WsMessage::Text(json.into())).await.is_err() {
                        return Err("relay socket write failed".into());
                    }
                }
            }
            incoming = relay_stream.next() => {
                let Some(Ok(msg)) = incoming else {
                    return Err("relay socket closed".into());
                };
                match msg {
                    WsMessage::Text(text) => {
                        let Ok(frame) = serde_json::from_str::<ControlFrame>(&text) else {
                            continue;
                        };
                        match frame {
                            ControlFrame::WsOpen { channel_id, target } => {
                                let subpath = match target.as_str() {
                                    "/terminal/ws" | "terminal_ws" => "/terminal/ws",
                                    _ => "/ws",
                                };
                                let (ch_tx, ch_rx) = mpsc::unbounded_channel::<String>();
                                channels.insert(channel_id.clone(), ch_tx);
                                let host_clone = host.clone();
                                let out_clone = out_tx.clone();
                                tokio::spawn(async move {
                                    run_e2ee_ws_channel(
                                        channel_id,
                                        local_port,
                                        subpath,
                                        host_clone,
                                        ch_rx,
                                        out_clone,
                                    )
                                    .await;
                                });
                            }
                            ControlFrame::WsFrame { channel_id, data, .. } => {
                                if let Some(tx) = channels.get(&channel_id) {
                                    if tx.send(data).is_err() {
                                        channels.remove(&channel_id);
                                    }
                                }
                            }
                            ControlFrame::WsClose { channel_id } => {
                                channels.remove(&channel_id);
                            }
                            ControlFrame::HttpReq {
                                req_id,
                                method,
                                path,
                                headers,
                                body_b64,
                            } => {
                                let e2ee_only = ConnectConfigFile::load_or_default(state_dir).e2ee_only;
                                let client_clone = http_client.clone();
                                let out_clone = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = forward_local_http(
                                        &client_clone,
                                        local_port,
                                        e2ee_only,
                                        req_id,
                                        &method,
                                        &path,
                                        headers,
                                        &body_b64,
                                    )
                                    .await;
                                    let _ = out_clone.send(res);
                                });
                            }
                            ControlFrame::HttpRes { .. } => {}
                        }
                    }
                    WsMessage::Ping(payload) => {
                        let _ = relay_sink.send(WsMessage::Pong(payload)).await;
                    }
                    WsMessage::Close(_) => return Ok(()),
                    _ => {}
                }
            }
        }
    }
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
    if to_relay_tx
        .send(ControlFrame::WsFrame {
            channel_id: channel_id.clone(),
            data: hello_json,
            binary: false,
        })
        .is_err()
    {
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
                    Ok(plaintext) => {
                        if local_sink.send(WsMessage::Text(plaintext.into())).await.is_err() {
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
                        let Ok(sealed) = cipher.seal_text(&text) else {
                            break;
                        };
                        if to_relay_tx
                            .send(ControlFrame::WsFrame {
                                channel_id: channel_id.clone(),
                                data: sealed,
                                binary: false,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    WsMessage::Binary(bin) => {
                        let b64_inner = format!("__bin__:{}", B64.encode(&bin));
                        let Ok(sealed) = cipher.seal_text(&b64_inner) else {
                            break;
                        };
                        if to_relay_tx
                            .send(ControlFrame::WsFrame {
                                channel_id: channel_id.clone(),
                                data: sealed,
                                binary: false,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    WsMessage::Close(_) => break,
                    _ => {}
                }
            }
        }
    }

    let _ = to_relay_tx.send(ControlFrame::WsClose { channel_id });
}

#[allow(clippy::too_many_arguments)]
async fn forward_local_http(
    client: &reqwest::Client,
    local_port: u16,
    e2ee_only: bool,
    req_id: String,
    method: &str,
    path: &str,
    headers: HashMap<String, String>,
    body_b64: &str,
) -> ControlFrame {
    if e2ee_only && path != "/health" {
        let body = br#"{"success":false,"code":"E2EE_ONLY","error":"End-to-end encrypted relay mode is enabled on this host"}"#;
        let mut h = HashMap::new();
        h.insert("content-type".into(), "application/json".into());
        return ControlFrame::HttpRes {
            req_id,
            status: 403,
            headers: h,
            body_b64: B64.encode(body),
        };
    }

    let safe_path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    let target_url = format!("http://127.0.0.1:{local_port}{safe_path}");
    let Ok(http_method) = reqwest::Method::from_bytes(method.as_bytes()) else {
        return ControlFrame::HttpRes {
            req_id,
            status: 400,
            headers: HashMap::new(),
            body_b64: String::new(),
        };
    };

    let body_bytes = if body_b64.is_empty() {
        Vec::new()
    } else {
        B64.decode(body_b64.as_bytes()).unwrap_or_default()
    };

    let mut builder = client.request(http_method, &target_url);
    for (k, v) in headers {
        let lower = k.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host"
                | "connection"
                | "content-length"
                | "accept-encoding"
                | "x-forwarded-for"
                | "x-real-ip"
                | "cf-connecting-ip"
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
            let bytes = resp.bytes().await.unwrap_or_default();
            ControlFrame::HttpRes {
                req_id,
                status,
                headers: out_headers,
                body_b64: B64.encode(&bytes),
            }
        }
        Err(_) => ControlFrame::HttpRes {
            req_id,
            status: 502,
            headers: HashMap::new(),
            body_b64: String::new(),
        },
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
