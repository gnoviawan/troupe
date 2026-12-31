//! The desktop backend: one thread per socket (blocking `tungstenite`), a
//! channel back to the [`Driver`] that steps the machine, and blocking HTTP
//! through `ureq`. `https://` and `wss://` hosts use rustls with the OS
//! verifier, so a tunnel's public certificate and a CA the user installed both
//! pass; plain `http://` (loopback) skips TLS.

use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use rune_core::machine::Attempt;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use rustls_platform_verifier::BuilderVerifierExt;
use serde_json::Value;
use tungstenite::client::IntoClientRequest;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::http::{COMMAND_ID_HEADER, HTTP_BUDGET_MS, HttpError, HttpRequest, Method, RawWindow, parse_body, raw_body, raw_window};
use crate::machine::{Config, Effect, Event, Machine, SocketEvent};

/// How long a socket thread blocks on a read before it checks for frames to
/// write. It bounds the delay of an outgoing frame.
const READ_SLICE: Duration = Duration::from_millis(5);
/// The budget of the TCP connect and of each read or write of the upgrade, as
/// in [`crate::link::HANDSHAKE_S`].
const HANDSHAKE: Duration = Duration::from_secs(10);
/// How long one write may block on a peer that stopped reading.
const WRITE_BUDGET: Duration = Duration::from_secs(10);
/// The largest frame or message the host may send.
const MAX_MESSAGE: usize = 1 << 30;

enum Outgoing {
    Text(String),
    Close,
}

/// Runs one machine: carries its effects out and feeds it socket events and
/// timer ticks. Single-threaded; the socket threads only talk to it through a
/// channel.
pub struct Driver<M: Machine> {
    machine: M,
    events: Receiver<SocketEvent>,
    events_tx: Sender<SocketEvent>,
    sockets: HashMap<Attempt, Sender<Outgoing>>,
    wakes: Vec<f64>,
    outputs: VecDeque<M::Output>,
    epoch: Instant,
}

impl<M: Machine> Driver<M> {
    pub fn new(machine: M) -> Self {
        let (events_tx, events) = mpsc::channel();
        Self {
            machine,
            events,
            events_tx,
            sockets: HashMap::new(),
            wakes: Vec::new(),
            outputs: VecDeque::new(),
            epoch: Instant::now(),
        }
    }

    #[must_use]
    pub fn machine(&self) -> &M {
        &self.machine
    }

    /// Seconds since the driver started.
    #[must_use]
    pub fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    pub fn start(&mut self) {
        self.apply(Event::Start);
    }

    pub fn stop(&mut self) {
        self.apply(Event::Stop);
    }

    pub fn command(&mut self, command: M::Command) {
        self.apply(Event::Command(command));
    }

    /// The next output, waiting at most `timeout` for one.
    pub fn next(&mut self, timeout: Duration) -> Option<M::Output> {
        let deadline = self.now() + timeout.as_secs_f64();
        loop {
            if let Some(output) = self.outputs.pop_front() {
                return Some(output);
            }
            let now = self.now();
            if self.wakes.iter().any(|t| *t <= now) {
                self.wakes.retain(|t| *t > now);
                self.apply(Event::Tick);
                continue;
            }
            if now >= deadline {
                // A zero or spent timeout still takes an event that is ready.
                match self.events.try_recv() {
                    Ok(event) => {
                        self.apply(Event::Socket(event));
                        continue;
                    }
                    Err(_) => return None,
                }
            }
            let until = self.wakes.iter().copied().fold(deadline, f64::min);
            match self
                .events
                .recv_timeout(Duration::from_secs_f64((until - now).max(0.0)))
            {
                Ok(event) => self.apply(Event::Socket(event)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn apply(&mut self, event: Event<M::Command>) {
        let now = self.now();
        for effect in self.machine.step(event, now) {
            match effect {
                Effect::Open { socket, url } => {
                    let (tx, rx) = mpsc::channel();
                    self.sockets.insert(socket, tx);
                    let events = self.events_tx.clone();
                    thread::spawn(move || run_socket(socket, &url, &events, &rx));
                }
                Effect::Send { socket, text } => {
                    if let Some(tx) = self.sockets.get(&socket) {
                        let _ = tx.send(Outgoing::Text(text));
                    }
                }
                Effect::Sign { socket, .. } => {
                    let _ = self
                        .events_tx
                        .send(SocketEvent::Signed { socket, signature: None });
                }
                Effect::Close { socket } => {
                    if let Some(tx) = self.sockets.remove(&socket) {
                        let _ = tx.send(Outgoing::Close);
                    }
                }
                Effect::WakeAt(due) => self.wakes.push(due),
                Effect::Output(output) => self.outputs.push_back(output),
            }
        }
    }
}

impl<M: Machine> Drop for Driver<M> {
    fn drop(&mut self) {
        for (_, tx) in self.sockets.drain() {
            let _ = tx.send(Outgoing::Close);
        }
    }
}

fn run_socket(
    socket: Attempt,
    url: &str,
    events: &Sender<SocketEvent>,
    outgoing: &Receiver<Outgoing>,
) {
    let mut ws = match connect(url, HANDSHAKE) {
        Ok(ws) => ws,
        Err(e) => {
            log::info!("[client] connect {url} failed: {e}");
            let _ = events.send(SocketEvent::Closed { socket, code: None });
            return;
        }
    };
    let _ = events.send(SocketEvent::Opened(socket));
    let code = pump(socket, &mut ws, events, outgoing);
    let _ = events.send(SocketEvent::Closed { socket, code });
}

/// Open `ws://` or `wss://` within `budget` per step, then make reads return
/// every [`READ_SLICE`] so the pump can write between them.
fn connect(url: &str, budget: Duration) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    let request = url.into_client_request().map_err(|e| e.to_string())?;
    let secure = request.uri().scheme_str() == Some("wss");
    let host = request.uri().host().ok_or("no host in url")?;
    // An IPv6 literal keeps its brackets in the URI and the `Host` header,
    // but neither the TCP connect nor the TLS server name takes them.
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = request
        .uri()
        .port_u16()
        .unwrap_or(if secure { 443 } else { 80 });
    let tcp = connect_tcp(&host, port, budget)?;
    tcp.set_read_timeout(Some(budget))
        .and_then(|()| tcp.set_write_timeout(Some(budget)))
        .map_err(|e| e.to_string())?;
    let stream = if secure {
        let name = ServerName::try_from(host).map_err(|e| e.to_string())?;
        let tls = ClientConnection::new(tls_config()?, name).map_err(|e| e.to_string())?;
        MaybeTlsStream::Rustls(StreamOwned::new(tls, tcp))
    } else {
        MaybeTlsStream::Plain(tcp)
    };
    // tungstenite caps a frame at 16 MiB by default, and the host sends a
    // large chat's history as one bigger frame. The cap stays finite so a bad
    // length header fails the socket instead of one huge allocation.
    let config = WebSocketConfig::default()
        .max_frame_size(Some(MAX_MESSAGE))
        .max_message_size(Some(MAX_MESSAGE));
    let (ws, _) = tungstenite::client::client_with_config(request, stream, Some(config))
        .map_err(|e| e.to_string())?;
    let tcp = match ws.get_ref() {
        MaybeTlsStream::Plain(tcp) => tcp,
        MaybeTlsStream::Rustls(tls) => tls.get_ref(),
        _ => return Err("unexpected socket stream".into()),
    };
    tcp.set_read_timeout(Some(READ_SLICE))
        .and_then(|()| tcp.set_write_timeout(Some(WRITE_BUDGET)))
        .map_err(|e| e.to_string())?;
    Ok(ws)
}

fn connect_tcp(host: &str, port: u16, budget: Duration) -> Result<TcpStream, String> {
    let mut last = format!("{host} resolved to no address");
    for addr in (host, port).to_socket_addrs().map_err(|e| e.to_string())? {
        match TcpStream::connect_timeout(&addr, budget) {
            Ok(tcp) => return Ok(tcp),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// One rustls config for every `wss://` socket, on ring with the OS verifier.
fn tls_config() -> Result<Arc<ClientConfig>, String> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .and_then(BuilderVerifierExt::with_platform_verifier)
                .map(|b| Arc::new(b.with_no_client_auth()))
                .map_err(|e| format!("tls setup failed: {e}"))
        })
        .clone()
}

/// Moves frames both ways until the socket ends; returns its close code.
fn pump(
    socket: Attempt,
    ws: &mut WebSocket<MaybeTlsStream<TcpStream>>,
    events: &Sender<SocketEvent>,
    outgoing: &Receiver<Outgoing>,
) -> Option<u16> {
    loop {
        loop {
            match outgoing.try_recv() {
                Ok(Outgoing::Text(text)) => {
                    if let Err(e) = ws.send(Message::text(text)) {
                        log::info!("[client] send failed: {e}");
                        return None;
                    }
                }
                Ok(Outgoing::Close) | Err(TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    let _ = ws.flush();
                    return None;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        match ws.read() {
            Ok(Message::Text(text)) => {
                if events
                    .send(SocketEvent::Text(socket, text.to_string()))
                    .is_err()
                {
                    return None;
                }
            }
            Ok(Message::Close(frame)) => {
                // Sends the close reply tungstenite queued.
                let _ = ws.flush();
                return frame.map(|f| u16::from(f.code));
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => {
                log::info!("[client] socket ended: {e}");
                return None;
            }
        }
    }
}

/// The one HTTP agent for every native request: its connection pool is what keeps a keep-alive
/// socket for the next call, so a git-panel refresh chain reuses the connection React's
/// `fetch` does instead of paying a fresh TCP/TLS handshake per request. Timeouts are set per
/// request (they do not affect pool sharing).
pub fn http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .build()
            .into()
    })
}

/// Send one HTTP request to an absolute `url` with custom headers and return `(status, body)`.
pub fn http_send_raw(
    url: &str,
    method: Method,
    headers: &[(String, String)],
    body: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    send_raw_within(url, method, headers, body, Duration::from_millis(HTTP_BUDGET_MS))
}

/// [`http_send_raw`], given up after `budget`.
fn send_raw_within(
    url: &str,
    method: Method,
    headers: &[(String, String)],
    body: Option<&str>,
    budget: Duration,
) -> Result<(u16, Vec<u8>), String> {
    let network = |e: ureq::Error| e.to_string();
    let agent = http_agent();
    let mut response = match method {
        Method::Get | Method::Delete => {
            let mut builder = if method == Method::Get {
                agent.get(url)
            } else {
                agent.delete(url)
            };
            builder = builder
                .config()
                .timeout_global(Some(budget))
                .build()
                .header("Accept", "application/json");
            for (name, value) in headers {
                builder = builder.header(name, value);
            }
            builder.call().map_err(network)?
        }
        Method::Post | Method::Put => {
            let mut builder = if method == Method::Post {
                agent.post(url)
            } else {
                agent.put(url)
            };
            builder = builder
                .config()
                .timeout_global(Some(budget))
                .build()
                .header("Accept", "application/json");
            for (name, value) in headers {
                builder = builder.header(name, value);
            }
            builder
                .content_type("application/json")
                .send(body.unwrap_or("").as_bytes())
                .map_err(network)?
        }
    };
    let status = response.status().as_u16();
    let bytes = response.body_mut().read_to_vec().map_err(network)?;
    Ok((status, bytes))
}

/// Send one HTTP request and read the Troupe body.
pub fn http_send(config: &Config, request: &HttpRequest) -> Result<Value, HttpError> {
    http_send_with(config, request, &[])
}

/// [`http_send`] with `extra` headers (the Connect edge's own credential on a relay route).
pub fn http_send_with(
    config: &Config,
    request: &HttpRequest,
    extra: &[(String, String)],
) -> Result<Value, HttpError> {
    request.check_transport(&config.base_url)?;
    let budget = Duration::from_millis(request.budget_ms());
    with_session(config, extra, |session| send_once(config, request, extra, session.as_deref(), budget))
}

/// The bearer a request carries: the legacy token, else the device session (`crate::session`).
fn bearer_header(config: &Config, session: Option<&str>) -> Option<String> {
    config.token.as_deref().or(session).map(|t| format!("Bearer {t}"))
}

/// The session exchange on native: blocking `POST`s to the config's own base URL, with the
/// route's extra headers (the Connect edge's credential on a relay route).
struct NativeExchange<'a> {
    base_url: &'a str,
    extra: &'a [(String, String)],
}

impl crate::session::Exchange for NativeExchange<'_> {
    type Guard = crate::session::ThreadFlight;
    fn guard(&self, key: &str) -> impl std::future::Future<Output = Self::Guard> {
        std::future::ready(crate::session::ThreadFlight::acquire(key))
    }
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }
    fn post(
        &self,
        path: &str,
        body: Option<String>,
    ) -> impl std::future::Future<Output = Result<(u16, Vec<u8>), String>> {
        let url = format!("{}{path}", self.base_url.trim_end_matches('/'));
        std::future::ready(http_send_raw(&url, Method::Post, self.extra, body.as_deref()))
    }
    fn sign_external(&self, _: &str, _: &str) -> impl std::future::Future<Output = Option<String>> {
        std::future::ready(None)
    }
}

/// Run one request with the device session a device-authenticated config needs.
fn with_session<R>(
    config: &Config,
    extra: &[(String, String)],
    mut attempt: impl FnMut(Option<String>) -> Result<R, HttpError>,
) -> Result<R, HttpError> {
    let exchange = NativeExchange { base_url: &config.base_url, extra };
    crate::session::block_on(crate::session::send(
        crate::session::global(),
        config,
        &exchange,
        |session| std::future::ready(attempt(session)),
    ))
}

/// One attempt, given up after `budget`.
fn send_once(
    config: &Config,
    request: &HttpRequest,
    extra: &[(String, String)],
    session: Option<&str>,
    budget: Duration,
) -> Result<Value, HttpError> {
    let agent = http_agent();
    let budget = Some(budget);
    let url = format!("{}{}", config.base_url.trim_end_matches('/'), request.path);
    let bearer = bearer_header(config, session);
    let network = |e: ureq::Error| HttpError::Network(e.to_string());
    let mut response = match request.method {
        Method::Get | Method::Delete => {
            let mut builder = if request.method == Method::Get {
                agent.get(&url).config().timeout_global(budget).build()
            } else {
                agent.delete(&url).config().timeout_global(budget).build()
            };
            if let Some(bearer) = &bearer {
                builder = builder.header("Authorization", bearer);
            }
            for (name, value) in extra {
                builder = builder.header(name, value);
            }
            if let Some(id) = &request.command_id {
                builder = builder.header(COMMAND_ID_HEADER, id);
            }
            if let Some(host_local) = config
                .host_local
                .as_ref()
                .and_then(|credential| credential.read())
            {
                builder = builder.header(troupe_protocol::HOST_LOCAL_HEADER, &host_local);
            }
            builder
                .header("Accept", "application/json")
                .call()
                .map_err(network)?
        }
        Method::Post | Method::Put => {
            let mut builder = if request.method == Method::Post {
                agent.post(&url).config().timeout_global(budget).build()
            } else {
                agent.put(&url).config().timeout_global(budget).build()
            };
            if let Some(bearer) = &bearer {
                builder = builder.header("Authorization", bearer);
            }
            for (name, value) in extra {
                builder = builder.header(name, value);
            }
            if let Some(id) = &request.command_id {
                builder = builder.header(COMMAND_ID_HEADER, id);
            }
            if let Some(host_local) = config
                .host_local
                .as_ref()
                .and_then(|credential| credential.read())
            {
                builder = builder.header(troupe_protocol::HOST_LOCAL_HEADER, &host_local);
            }
            let body = request
                .body
                .as_ref()
                .map_or_else(String::new, Value::to_string);
            builder
                .content_type("application/json")
                .send(body.as_bytes())
                .map_err(network)?
        }
    };
    let status = response.status().as_u16();
    let bytes = response.body_mut().read_to_vec().map_err(network)?;
    parse_body(status, &bytes)
}

/// How long a streamed reply may run (a large checkout streams for minutes).
const STREAM_BUDGET: Duration = Duration::from_secs(600);

/// `POST` a route that answers in NDJSON when it streams (`/worktree/create` with
/// `streamProgress`): each frame goes to `on_frame` as it arrives, and the `result` frame is
/// the outcome. A plain JSON reply (a refusal before the stream starts) reads as usual.
pub fn http_send_ndjson(
    config: &Config,
    request: &HttpRequest,
    on_frame: &mut dyn FnMut(Value),
) -> Result<Value, HttpError> {
    http_send_ndjson_with(config, request, &[], on_frame)
}

/// [`http_send_ndjson`] with `extra` headers.
pub fn http_send_ndjson_with(
    config: &Config,
    request: &HttpRequest,
    extra: &[(String, String)],
    on_frame: &mut dyn FnMut(Value),
) -> Result<Value, HttpError> {
    with_session(config, extra, |session| {
        stream_once(config, request, extra, session.as_deref(), on_frame)
    })
}

fn stream_once(
    config: &Config,
    request: &HttpRequest,
    extra: &[(String, String)],
    session: Option<&str>,
    on_frame: &mut dyn FnMut(Value),
) -> Result<Value, HttpError> {
    use std::io::Read;

    use crate::http::{NdjsonLines, is_ndjson, stream_result};

    let agent = http_agent();
    let url = format!("{}{}", config.base_url.trim_end_matches('/'), request.path);
    let network = |e: ureq::Error| HttpError::Network(e.to_string());
    let mut builder = agent
        .post(&url)
        .config()
        .timeout_global(Some(STREAM_BUDGET))
        .build();
    if let Some(bearer) = bearer_header(config, session) {
        builder = builder.header("Authorization", &bearer);
    }
    for (name, value) in extra {
        builder = builder.header(name, value);
    }
    if let Some(id) = &request.command_id {
        builder = builder.header(COMMAND_ID_HEADER, id);
    }
    if let Some(host_local) = config
        .host_local
        .as_ref()
        .and_then(|credential| credential.read())
    {
        builder = builder.header(troupe_protocol::HOST_LOCAL_HEADER, &host_local);
    }
    let body = request.body.as_ref().map_or_else(String::new, Value::to_string);
    let mut response = builder
        .header("Accept", "application/x-ndjson, application/json")
        .content_type("application/json")
        .send(body.as_bytes())
        .map_err(network)?;
    let status = response.status().as_u16();
    let streamed = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(is_ndjson);
    if !streamed {
        let bytes = response.body_mut().read_to_vec().map_err(network)?;
        return parse_body(status, &bytes);
    }
    let mut reader = response.body_mut().as_reader();
    let mut lines = NdjsonLines::default();
    let mut outcome = None;
    let mut chunk = [0_u8; 4096];
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|e| HttpError::Network(e.to_string()))?;
        let frames = if read == 0 {
            lines.finish().into_iter().collect()
        } else {
            lines.push(&chunk[..read])
        };
        for frame in frames {
            if let Some(result) = stream_result(&frame) {
                outcome = Some(result);
            } else {
                on_frame(frame);
            }
        }
        // The result is the last frame: a later read error must not discard it.
        if let Some(result) = outcome.take() {
            return result;
        }
        if read == 0 {
            break;
        }
    }
    outcome.unwrap_or_else(|| Err(HttpError::Network("the stream ended without a result".into())))
}

/// The largest body [`http_get_bytes`] reads: the host's video limit (`MEDIA_MAX_BYTES`).
pub const MAX_RAW_BYTES: u64 = 100 * 1024 * 1024;

/// `GET path` for a raw body (`/fs/raw`): the bytes on success, else the Troupe refusal.
pub fn http_get_bytes(config: &Config, path: &str) -> Result<Vec<u8>, HttpError> {
    http_get_bytes_with(config, path, &[])
}

/// [`http_get_bytes`] with `extra` headers.
pub fn http_get_bytes_with(
    config: &Config,
    path: &str,
    extra: &[(String, String)],
) -> Result<Vec<u8>, HttpError> {
    // `/health` is public, and a probe must not wait on a session exchange.
    if path == "/health" {
        return bytes_once(config, path, extra, None).and_then(|(status, body)| raw_body(status, body));
    }
    with_session(config, extra, |session| {
        bytes_once(config, path, extra, session.as_deref()).and_then(|(status, body)| raw_body(status, body))
    })
}

/// `GET` one `/fs/raw` byte window (`path` carries its `offset` and `length`).
pub fn http_get_window_with(
    config: &Config,
    path: &str,
    extra: &[(String, String)],
) -> Result<RawWindow, HttpError> {
    with_session(config, extra, |session| {
        bytes_once(config, path, extra, session.as_deref()).and_then(|(status, body)| raw_window(status, body))
    })
}

fn bytes_once(
    config: &Config,
    path: &str,
    extra: &[(String, String)],
    session: Option<&str>,
) -> Result<(u16, Vec<u8>), HttpError> {
    let agent = http_agent();
    let url = format!("{}{}", config.base_url.trim_end_matches('/'), path);
    let network = |e: ureq::Error| HttpError::Network(e.to_string());
    let mut builder = agent
        .get(&url)
        .config()
        .timeout_global(Some(Duration::from_secs(if path == "/health" { 10 } else { 120 })))
        .build();
    if let Some(bearer) = bearer_header(config, session) {
        builder = builder.header("Authorization", &bearer);
    }
    for (name, value) in extra {
        builder = builder.header(name, value);
    }
    let mut response = builder.call().map_err(network)?;
    let status = response.status().as_u16();
    let bytes = response.body_mut().with_config().limit(MAX_RAW_BYTES + 1).read_to_vec().map_err(network)?;
    Ok((status, bytes))
}

/// The largest picture [`http_get_image`] reads: the host's image limit (`MEDIA_MAX_BYTES.image`).
pub const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;

/// `GET url` for an image on the web (a chat image's `https:` address), as a browser loads an
/// `<img>`: no Troupe credentials, redirects followed, the body capped at
/// [`MAX_IMAGE_BYTES`]. The bytes on a 2xx, else a network error naming the status.
pub fn http_get_image(url: &str) -> Result<Vec<u8>, HttpError> {
    http_get_https(url, MAX_IMAGE_BYTES)
}

/// `GET url` for an `https:` body, no Troupe credentials, redirects kept on https, capped at
/// `max_bytes`. A chat video uses the host's video limit.
pub fn http_get_https(url: &str, max_bytes: u64) -> Result<Vec<u8>, HttpError> {
    if !url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
        return Err(HttpError::Network("only https resources load".into()));
    }
    let agent = http_agent();
    let network = |e: ureq::Error| HttpError::Network(e.to_string());
    // Redirects too: an https image never lands from a plain http hop.
    let mut response = agent
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(60)))
        .https_only(true)
        .build()
        .call()
        .map_err(network)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(HttpError::Network(format!("HTTP {status}")));
    }
    let bytes = response.body_mut().with_config().limit(max_bytes + 1).read_to_vec().map_err(network)?;
    if bytes.len() as u64 > max_bytes {
        return Err(HttpError::Network("the response is too large".into()));
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod native_tests;
