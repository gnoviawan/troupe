//! The browser backend: `web-sys` WebSockets whose callbacks queue
//! [`SocketEvent`]s for a [`WebDriver`], and HTTP through `fetch`. The page owns
//! the clock and the event loop: it calls [`WebDriver::pump`] when `notify`
//! fires or [`WebDriver::next_wake`] comes due.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use rune_core::machine::Attempt;
use base64::Engine;
use serde_json::Value;
use troupe_protocol::ws::AuthChallenge;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::{Closure, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortSignal, CloseEvent, Headers, MessageEvent, Request, RequestInit, Response, WebSocket,
};

use crate::browser_device;
use crate::device::{WEBCRYPTO_SIGNATURE_PENDING, transcript};
use crate::http::{COMMAND_ID_HEADER, HttpError, HttpRequest, Method, RawWindow, parse_body, raw_body, raw_window};
use crate::machine::{Config, Effect, Event, Machine, SocketEvent};

type Queue = Rc<RefCell<VecDeque<SocketEvent>>>;

thread_local! {
    /// The Connect session this page is signed in with, offered on its relay sockets.
    static RELAY_BEARER: RefCell<Option<crate::relay_bearer::RelayBearer>> = const { RefCell::new(None) };
}

/// Sets the Connect session every relay socket this page opens from now on offers the edge
/// (`relay_bearer`). One per page: a browser page is signed in to one account, whichever
/// computer a socket goes to.
pub fn set_relay_bearer(bearer: Option<crate::relay_bearer::RelayBearer>) {
    RELAY_BEARER.with(|b| *b.borrow_mut() = bearer);
}

/// One open browser socket and the callbacks that must live as long as it.
struct Socket {
    ws: WebSocket,
    _on_open: Closure<dyn FnMut(web_sys::Event)>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_close: Closure<dyn FnMut(CloseEvent)>,
}

impl Socket {
    fn open(
        socket: Attempt,
        url: &str,
        queue: &Queue,
        notify: &Rc<dyn Fn()>,
    ) -> Result<Self, JsValue> {
        let protocols = RELAY_BEARER.with(|b| crate::relay_bearer::subprotocols(url, b.borrow().as_ref()));
        let ws = match protocols {
            Some([relay, bearer]) => {
                let list = js_sys::Array::of2(&JsValue::from_str(&relay), &JsValue::from_str(&bearer));
                WebSocket::new_with_str_sequence(url, &list)?
            }
            None => WebSocket::new(url)?,
        };
        let push = |queue: &Queue, notify: &Rc<dyn Fn()>| {
            let (queue, notify) = (queue.clone(), notify.clone());
            move |event: SocketEvent| {
                queue.borrow_mut().push_back(event);
                notify();
            }
        };
        let opened = push(queue, notify);
        let on_open =
            Closure::<dyn FnMut(web_sys::Event)>::new(move |_| opened(SocketEvent::Opened(socket)));
        let text = push(queue, notify);
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            if let Some(frame) = event.data().as_string() {
                text(SocketEvent::Text(socket, frame));
            }
        });
        let closed = push(queue, notify);
        let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| {
            closed(SocketEvent::Closed {
                socket,
                code: Some(event.code()),
            });
        });
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        Ok(Self {
            ws,
            _on_open: on_open,
            _on_message: on_message,
            _on_close: on_close,
        })
    }
}

/// Dropping a socket (an explicit close or the driver going away) detaches its
/// handlers before their closures are freed, and closes it.
impl Drop for Socket {
    fn drop(&mut self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close();
    }
}

/// Runs one machine in the page.
pub struct WebDriver<M: Machine> {
    machine: M,
    queue: Queue,
    notify: Rc<dyn Fn()>,
    sockets: HashMap<Attempt, Socket>,
    wakes: Vec<f64>,
    challenges: HashMap<Attempt, AuthChallenge>,
}

impl<M: Machine> WebDriver<M> {
    /// `notify` runs when a socket event is queued; it should schedule a pump.
    pub fn new(machine: M, notify: Rc<dyn Fn()>) -> Self {
        Self {
            machine,
            queue: Rc::default(),
            notify,
            sockets: HashMap::new(),
            wakes: Vec::new(),
            challenges: HashMap::new(),
        }
    }

    #[must_use]
    pub fn machine(&self) -> &M {
        &self.machine
    }

    /// The earliest time the page must call [`Self::pump`] again.
    #[must_use]
    pub fn next_wake(&self) -> Option<f64> {
        self.wakes.iter().copied().reduce(f64::min)
    }

    /// Step the machine with `event` and every queued socket event and due timer.
    pub fn pump(&mut self, event: Option<Event<M::Command>>, now: f64) -> Vec<M::Output> {
        let mut outputs = Vec::new();
        if let Some(event) = event {
            self.apply(event, now, &mut outputs);
        }
        loop {
            let next = self.queue.borrow_mut().pop_front();
            match next {
                Some(event) => self.apply(Event::Socket(event), now, &mut outputs),
                None => break,
            }
        }
        if self.wakes.iter().any(|t| *t <= now) {
            self.wakes.retain(|t| *t > now);
            self.apply(Event::Tick, now, &mut outputs);
        }
        outputs
    }

    fn remember_challenge(&mut self, socket: Attempt, text: &str) {
        let Ok(frame) = serde_json::from_str::<Value>(text) else { return };
        let mut events = Vec::new();
        if frame.get("type").and_then(Value::as_str) == Some("events") {
            events.extend(frame.get("events").and_then(Value::as_array).cloned().unwrap_or_default());
        } else {
            events.push(frame);
        }
        for event in events {
            if event.get("type").and_then(Value::as_str) == Some("authChallenge")
                && let Some(payload) = event.get("payload").cloned()
                && let Ok(challenge) = serde_json::from_value::<AuthChallenge>(payload)
            {
                self.challenges.insert(socket, challenge);
            }
        }
    }

    fn close_socket(&mut self, socket: Attempt) {
        self.sockets.remove(&socket);
        self.challenges.remove(&socket);
        self.queue
            .borrow_mut()
            .retain(|ev| ev_socket(ev) != Some(socket));
    }

    fn abort_socket(&mut self, socket: Attempt) {
        self.close_socket(socket);
        self.queue
            .borrow_mut()
            .push_back(SocketEvent::Closed { socket, code: None });
        (self.notify)();
    }

    /// Send an authenticate signed by the page's non-extractable WebCrypto key.
    /// The machine's placeholder proves nothing and must never reach the network;
    /// if asynchronous signing cannot finish the socket closes instead.
    fn send_text(&mut self, socket: Attempt, text: String) {
        let Some(websocket) = self.sockets.get(&socket).map(|socket| socket.ws.clone()) else { return };
        let Ok(mut frame) = serde_json::from_str::<Value>(&text) else {
            Self::send_raw(&websocket, &text);
            return;
        };
        let payload = frame.get("payload").cloned().unwrap_or_default();
        let browser_signature = frame.get("type").and_then(Value::as_str) == Some("authenticate")
            && payload.get("signature").and_then(Value::as_str) == Some(WEBCRYPTO_SIGNATURE_PENDING);
        if !browser_signature {
            Self::send_raw(&websocket, &text);
            return;
        }
        let Some(challenge) = self.challenges.get(&socket).cloned() else {
            log::warn!("[client] dropping a device authenticate with no pinned challenge");
            self.abort_socket(socket);
            return;
        };
        let secret = ["credential", "pairingCode", "connectGrant", "token"]
            .iter()
            .find_map(|key| payload.get(*key).and_then(Value::as_str).map(str::to_owned));
        let public_spki = payload.get("publicSpki").and_then(Value::as_str).map(str::to_owned);
        let Some((secret, public_spki)) = secret.zip(public_spki) else {
            self.abort_socket(socket);
            return;
        };
        let text = transcript(&challenge, &secret, &public_spki);
        let Some(promise) = browser_device::sign(&public_spki, &text) else {
            log::warn!("[client] browser device key is unavailable; closing the socket");
            self.abort_socket(socket);
            return;
        };
        // Only a new key's enrollment waits for IndexedDB; an issued credential goes
        // out now and a refused write is retried on the next handshake.
        let commit = crate::device::enrolls_new_key(&payload)
            .then(|| browser_device::pending_commit(&public_spki))
            .flatten();
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(e) = browser_device::committed(commit).await {
                log::warn!("[client] {e}; closing the socket before authenticating");
                let _ = websocket.close();
                return;
            }
            let signed = JsFuture::from(promise).await.ok().and_then(|value| value.as_string());
            let valid = signed
                .as_ref()
                .and_then(|signature| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(signature).ok())
                .is_some_and(|signature| signature.len() == 64);
            if !valid {
                log::warn!("[client] browser device signing failed; closing the socket");
                let _ = websocket.close();
                return;
            }
            frame["payload"]["signature"] = Value::String(signed.unwrap_or_default());
            Self::send_raw(&websocket, &frame.to_string());
        });
    }

    fn send_raw(websocket: &WebSocket, text: &str) {
        if let Err(e) = websocket.send_with_str(text) {
            log::info!("[client] WebSocket send failed: {e:?}");
        }
    }

    fn apply(&mut self, event: Event<M::Command>, now: f64, outputs: &mut Vec<M::Output>) {
        if let Event::Socket(SocketEvent::Text(socket, text)) = &event {
            self.remember_challenge(*socket, text);
        }
        if let Event::Socket(SocketEvent::Closed { socket, .. }) = &event {
            self.challenges.remove(socket);
        }
        for effect in self.machine.step(event, now) {
            match effect {
                Effect::Open { socket, url } => {
                    match Socket::open(socket, &url, &self.queue, &self.notify) {
                        Ok(s) => {
                            self.sockets.insert(socket, s);
                        }
                        Err(e) => {
                            log::info!("[client] WebSocket {url} failed: {e:?}");
                            self.queue
                                .borrow_mut()
                                .push_back(SocketEvent::Closed { socket, code: None });
                            (self.notify)();
                        }
                    }
                }
                Effect::Send { socket, text } => self.send_text(socket, text),
                Effect::Sign {
                    socket,
                    public_spki,
                    transcript,
                    await_commit,
                } => {
                    let Some(promise) = browser_device::sign(&public_spki, &transcript) else {
                        self.queue
                            .borrow_mut()
                            .push_back(SocketEvent::Signed { socket, signature: None });
                        (self.notify)();
                        continue;
                    };
                    let queue = self.queue.clone();
                    let notify = self.notify.clone();
                    let commit = await_commit.then(|| browser_device::pending_commit(&public_spki)).flatten();
                    wasm_bindgen_futures::spawn_local(async move {
                        let durable = browser_device::committed(commit).await;
                        let signed = match durable {
                            Ok(()) => JsFuture::from(promise).await.ok().and_then(|value| value.as_string()),
                            Err(e) => {
                                log::warn!("[client] {e}; refusing to sign the route challenge");
                                None
                            }
                        };
                        let signature = signed.filter(|sig| {
                            base64::engine::general_purpose::URL_SAFE_NO_PAD
                                .decode(sig)
                                .is_ok_and(|bytes| bytes.len() == 64)
                        });
                        queue
                            .borrow_mut()
                            .push_back(SocketEvent::Signed { socket, signature });
                        notify();
                    });
                }
                Effect::Close { socket } => self.close_socket(socket),
                Effect::WakeAt(due) => self.wakes.push(due),
                Effect::Output(output) => outputs.push(output),
            }
        }
    }
}

fn ev_socket(event: &SocketEvent) -> Option<Attempt> {
    Some(match event {
        SocketEvent::Opened(socket) | SocketEvent::Text(socket, _) => *socket,
        SocketEvent::Signed { socket, .. } | SocketEvent::Closed { socket, .. } => *socket,
    })
}

/// Send one HTTP request to an absolute `url` with custom headers and return `(status, body)`.
pub async fn http_send_raw(
    url: &str,
    method: Method,
    extra_headers: &[(String, String)],
    body: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    let js = |e: JsValue| format!("{e:?}");
    let headers = Headers::new().map_err(js)?;
    headers.set("Accept", "application/json").map_err(js)?;
    for (name, value) in extra_headers {
        headers.set(name, value).map_err(js)?;
    }
    let init = RequestInit::new();
    init.set_method(method.as_str());
    if let (Some(body), Method::Post | Method::Put) = (body, method) {
        headers.set("Content-Type", "application/json").map_err(js)?;
        init.set_body(&JsValue::from_str(body));
    }
    init.set_headers(&headers);
    init.set_signal(Some(&AbortSignal::timeout_with_u32(HTTP_BUDGET_MS)));
    let req = Request::new_with_str_and_init(url, &init).map_err(js)?;
    let window = web_sys::window().ok_or_else(|| "no window".to_owned())?;
    let response: Response = JsFuture::from(window.fetch_with_request(&req))
        .await
        .map_err(js)?
        .dyn_into()
        .map_err(js)?;
    let status = response.status();
    let buffer = JsFuture::from(response.array_buffer().map_err(js)?)
        .await
        .map_err(js)?;
    Ok((status, js_sys::Uint8Array::new(&buffer).to_vec()))
}

/// One request, body included, may take this long, as on native.
const HTTP_BUDGET_MS: u32 = 30_000;

/// `GET path` for a raw body (`/fs/raw`): the bytes on success, else the Troupe refusal.
pub async fn http_get_bytes(config: &Config, path: &str) -> Result<Vec<u8>, HttpError> {
    http_get_bytes_with(config, path, &[]).await
}

/// [`http_get_bytes`] with `extra` headers (the Connect edge's own credential on a relay route).
pub async fn http_get_bytes_with(
    config: &Config,
    path: &str,
    extra: &[(String, String)],
) -> Result<Vec<u8>, HttpError> {
    // `/health` is public, and a probe must not wait on a session exchange.
    if path == "/health" {
        return bytes_once(config, path, extra, None).await.and_then(|(status, body)| raw_body(status, body));
    }
    with_session(config, extra, |session| async move {
        bytes_once(config, path, extra, session).await.and_then(|(status, body)| raw_body(status, body))
    })
    .await
}

/// `GET` one `/fs/raw` byte window (`path` carries its `offset` and `length`).
pub async fn http_get_window_with(
    config: &Config,
    path: &str,
    extra: &[(String, String)],
) -> Result<RawWindow, HttpError> {
    with_session(config, extra, |session| async move {
        bytes_once(config, path, extra, session).await.and_then(|(status, body)| raw_window(status, body))
    })
    .await
}

/// The bearer a request carries: the legacy token, else the device session (`crate::session`).
fn bearer_header(config: &Config, session: Option<&str>) -> Option<String> {
    config.token.as_deref().or(session).map(|t| format!("Bearer {t}"))
}

/// The session exchange in the browser: `fetch` `POST`s to the config's own base URL, with the
/// route's extra headers, signed by the page's non-extractable WebCrypto key.
struct WebExchange<'a> {
    base_url: &'a str,
    extra: &'a [(String, String)],
}

impl crate::session::Exchange for WebExchange<'_> {
    type Guard = crate::session::LocalFlight;
    fn guard(&self, key: &str) -> impl std::future::Future<Output = Self::Guard> {
        thread_local! {
            static FLIGHTS: std::rc::Rc<crate::session::LocalFlights> = std::rc::Rc::default();
        }
        FLIGHTS.with(|flights| flights.acquire(key))
    }
    fn now_ms(&self) -> u64 {
        js_sys::Date::now() as u64
    }
    fn post(
        &self,
        path: &str,
        body: Option<String>,
    ) -> impl std::future::Future<Output = Result<(u16, Vec<u8>), String>> {
        let url = format!("{}{path}", self.base_url.trim_end_matches('/'));
        let extra = self.extra;
        async move { http_send_raw(&url, Method::Post, extra, body.as_deref()).await }
    }
    fn sign_external(
        &self,
        public_spki: &str,
        transcript: &str,
    ) -> impl std::future::Future<Output = Option<String>> {
        let promise = browser_device::sign(public_spki, transcript);
        async move {
            let signed = JsFuture::from(promise?).await.ok()?.as_string()?;
            let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&signed).ok()?;
            (raw.len() == 64).then_some(signed)
        }
    }
}

/// Run one request with the device session a device-authenticated config needs.
async fn with_session<R, F, Fut>(
    config: &Config,
    extra: &[(String, String)],
    attempt: F,
) -> Result<R, HttpError>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: std::future::Future<Output = Result<R, HttpError>>,
{
    let exchange = WebExchange { base_url: &config.base_url, extra };
    crate::session::send(crate::session::global(), config, &exchange, attempt).await
}

async fn bytes_once(
    config: &Config,
    path: &str,
    extra: &[(String, String)],
    session: Option<String>,
) -> Result<(u16, Vec<u8>), HttpError> {
    let js = |e: JsValue| HttpError::Network(format!("{e:?}"));
    let url = format!("{}{}", config.base_url.trim_end_matches('/'), path);
    let headers = Headers::new().map_err(js)?;
    if let Some(bearer) = bearer_header(config, session.as_deref()) {
        headers.set("Authorization", &bearer).map_err(js)?;
    }
    for (name, value) in extra {
        headers.set(name, value).map_err(js)?;
    }
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_headers(&headers);
    init.set_signal(Some(&AbortSignal::timeout_with_u32(if path == "/health" { 10_000 } else { 4 * HTTP_BUDGET_MS })));
    let req = Request::new_with_str_and_init(&url, &init).map_err(js)?;
    let window = web_sys::window().ok_or_else(|| HttpError::Network("no window".into()))?;
    let response: Response = JsFuture::from(window.fetch_with_request(&req)).await.map_err(js)?.dyn_into().map_err(js)?;
    let status = response.status();
    let buffer = JsFuture::from(response.array_buffer().map_err(js)?).await.map_err(js)?;
    Ok((status, js_sys::Uint8Array::new(&buffer).to_vec()))
}

/// Send one HTTP request with `fetch` and read the Troupe body.
pub async fn http_send(config: &Config, request: &HttpRequest) -> Result<Value, HttpError> {
    http_send_with(config, request, &[]).await
}

/// [`http_send`] with `extra` headers.
pub async fn http_send_with(
    config: &Config,
    request: &HttpRequest,
    extra: &[(String, String)],
) -> Result<Value, HttpError> {
    request.check_transport(&config.base_url)?;
    with_session(config, extra, |session| send_once(config, request, extra, session)).await
}

async fn send_once(
    config: &Config,
    request: &HttpRequest,
    extra: &[(String, String)],
    session: Option<String>,
) -> Result<Value, HttpError> {
    let js = |e: JsValue| HttpError::Network(format!("{e:?}"));
    let url = format!("{}{}", config.base_url.trim_end_matches('/'), request.path);
    let headers = Headers::new().map_err(js)?;
    headers.set("Accept", "application/json").map_err(js)?;
    let bearer = bearer_header(config, session.as_deref()).map(|bearer| ("Authorization".to_owned(), bearer));
    let host_local = config
        .host_local
        .as_ref()
        .and_then(|credential| credential.read())
        .map(|token| (troupe_protocol::HOST_LOCAL_HEADER.to_owned(), token));
    let credentials: Vec<(String, String)> = bearer.into_iter().chain(extra.iter().cloned()).chain(host_local).collect();
    for (name, value) in &credentials {
        headers.set(name, value).map_err(js)?;
    }
    if let Some(id) = &request.command_id {
        headers.set(COMMAND_ID_HEADER, id).map_err(js)?;
    }
    let init = RequestInit::new();
    init.set_method(request.method.as_str());
    if let (Some(body), Method::Post | Method::Put) = (&request.body, request.method) {
        headers
            .set("Content-Type", "application/json")
            .map_err(js)?;
        init.set_body(&JsValue::from_str(&body.to_string()));
    }
    init.set_headers(&headers);
    // The signal also aborts the body read below.
    init.set_signal(Some(&AbortSignal::timeout_with_u32(u32::try_from(request.budget_ms()).unwrap_or(u32::MAX))));
    let req = Request::new_with_str_and_init(&url, &init).map_err(js)?;
    let window = web_sys::window().ok_or_else(|| HttpError::Network("no window".into()))?;
    let response: Response = JsFuture::from(window.fetch_with_request(&req))
        .await
        .map_err(js)?
        .dyn_into()
        .map_err(js)?;
    let status = response.status();
    if response.ok() {
        crate::report_target::accepted(&config.base_url, credentials);
    }
    let buffer = JsFuture::from(response.array_buffer().map_err(js)?)
        .await
        .map_err(js)?;
    parse_body(status, &js_sys::Uint8Array::new(&buffer).to_vec())
}

/// How long a streamed reply may run (a large checkout streams for minutes).
const STREAM_BUDGET_MS: u32 = 600_000;

/// `POST` a route that answers in NDJSON when it streams (`/worktree/create` with
/// `streamProgress`): each frame goes to `on_frame` as the body arrives, and the `result`
/// frame is the outcome. A plain JSON reply (a refusal before the stream starts) reads as
/// usual.
pub async fn http_send_ndjson(
    config: &Config,
    request: &HttpRequest,
    on_frame: impl FnMut(Value),
) -> Result<Value, HttpError> {
    http_send_ndjson_with(config, request, &[], on_frame).await
}

/// [`http_send_ndjson`] with `extra` headers.
pub async fn http_send_ndjson_with(
    config: &Config,
    request: &HttpRequest,
    extra: &[(String, String)],
    on_frame: impl FnMut(Value),
) -> Result<Value, HttpError> {
    // A refusal before the stream starts is plain JSON, so a retry never repeats a frame.
    let on_frame = RefCell::new(on_frame);
    with_session(config, extra, |session| stream_once(config, request, extra, session, &on_frame)).await
}

async fn stream_once(
    config: &Config,
    request: &HttpRequest,
    extra: &[(String, String)],
    session: Option<String>,
    on_frame: &RefCell<impl FnMut(Value)>,
) -> Result<Value, HttpError> {
    use crate::http::{NdjsonLines, is_ndjson, stream_result};

    let js = |e: JsValue| HttpError::Network(format!("{e:?}"));
    let url = format!("{}{}", config.base_url.trim_end_matches('/'), request.path);
    let headers = Headers::new().map_err(js)?;
    headers.set("Accept", "application/x-ndjson, application/json").map_err(js)?;
    headers.set("Content-Type", "application/json").map_err(js)?;
    if let Some(bearer) = bearer_header(config, session.as_deref()) {
        headers.set("Authorization", &bearer).map_err(js)?;
    }
    for (name, value) in extra {
        headers.set(name, value).map_err(js)?;
    }
    if let Some(id) = &request.command_id {
        headers.set(COMMAND_ID_HEADER, id).map_err(js)?;
    }
    if let Some(host_local) = config
        .host_local
        .as_ref()
        .and_then(|credential| credential.read())
    {
        headers
            .set(troupe_protocol::HOST_LOCAL_HEADER, &host_local)
            .map_err(js)?;
    }
    let init = RequestInit::new();
    init.set_method(Method::Post.as_str());
    if let Some(body) = &request.body {
        init.set_body(&JsValue::from_str(&body.to_string()));
    }
    init.set_headers(&headers);
    init.set_signal(Some(&AbortSignal::timeout_with_u32(STREAM_BUDGET_MS)));
    let req = Request::new_with_str_and_init(&url, &init).map_err(js)?;
    let window = web_sys::window().ok_or_else(|| HttpError::Network("no window".into()))?;
    let response: Response = JsFuture::from(window.fetch_with_request(&req))
        .await
        .map_err(js)?
        .dyn_into()
        .map_err(js)?;
    let status = response.status();
    let streamed = response
        .headers()
        .get("content-type")
        .ok()
        .flatten()
        .is_some_and(|t| is_ndjson(&t));
    let body = response.body().filter(|_| streamed);
    let Some(body) = body else {
        let buffer = JsFuture::from(response.array_buffer().map_err(js)?)
            .await
            .map_err(js)?;
        return parse_body(status, &js_sys::Uint8Array::new(&buffer).to_vec());
    };
    let reader: web_sys::ReadableStreamDefaultReader = body
        .get_reader()
        .dyn_into()
        .map_err(|_| HttpError::Network("no stream reader".into()))?;
    let mut lines = NdjsonLines::default();
    let mut outcome = None;
    loop {
        let chunk = JsFuture::from(reader.read()).await.map_err(js)?;
        let done = js_sys::Reflect::get(&chunk, &JsValue::from_str("done"))
            .map_err(js)?
            .as_bool()
            .unwrap_or(true);
        let frames = if done {
            lines.finish().into_iter().collect()
        } else {
            let value = js_sys::Reflect::get(&chunk, &JsValue::from_str("value")).map_err(js)?;
            lines.push(&js_sys::Uint8Array::new(&value).to_vec())
        };
        for frame in frames {
            if let Some(result) = stream_result(&frame) {
                outcome = Some(result);
            } else {
                (on_frame.borrow_mut())(frame);
            }
        }
        // The result is the last frame: a later read error must not discard it.
        if let Some(result) = outcome.take() {
            return result;
        }
        if done {
            break;
        }
    }
    outcome.unwrap_or_else(|| Err(HttpError::Network("the stream ended without a result".into())))
}
