//! The app's `/ws` link to the Troupe server, one backend per target. Both take commands from
//! the view's handlers and hand outputs back to `poll`; the machine itself is `client::ws`.
//!
//! Native: the blocking `client::native::Driver` runs on its own thread and wakes the window
//! when an output is queued. Web: the page's `client::web::WebDriver` is pumped from `poll`,
//! and a `setTimeout` wakes the page for the machine's next timer.

use client::http::{HttpError, HttpRequest};
use client::{Config, ws};
use rune::Waker;
use serde_json::Value;

pub use crate::host_fetch::Fetch;

/// `/health` is bare JSON. [`client::http::parse_body`] rejects it as "not a Troupe body".
pub(crate) fn bare_health(tag: &Fetch) -> bool {
    matches!(
        tag,
        Fetch::HostHealth
            | Fetch::RelayPlaintextProbe(_)
            | Fetch::About(crate::settings_server::AboutFetch::TunnelHealth)
    )
}

/// Read a `/health` body. The route has no `{success, data}` envelope.
pub(crate) fn decode_bare_health(bytes: &[u8]) -> Result<Value, HttpError> {
    serde_json::from_slice(bytes).map_err(|error| HttpError::Network(error.to_string()))
}

pub type Fetched = (Fetch, Result<Value, HttpError>);
/// One frame of a streamed reply, by what the stream is for.
pub type Streamed = (Fetch, Value);
/// A media file's path and its raw bytes (`GET /fs/raw`).
pub type MediaFetched = (String, Result<Vec<u8>, HttpError>);

pub(crate) fn raw_path(path: &str) -> String {
    format!("/fs/raw?path={}", ui::composer::encode_query(path))
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::collections::VecDeque;
    use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::Duration;

    use client::native::Driver;

    use super::*;
    use crate::host_plaintext::Held;

    /// How long the link thread waits for an output before it takes new commands.
    const SLICE: Duration = Duration::from_millis(15);

    type PreviewJob = (HttpRequest, Fetch, Vec<(String, String)>);
    type PreviewShared = Arc<(Mutex<PreviewQueue>, Condvar)>;

    #[derive(Default)]
    struct PreviewQueue {
        jobs: VecDeque<PreviewJob>,
        closed: bool,
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// One of a small fixed pool. Jobs wait in the shared queue instead of each
    /// becoming its own OS thread.
    fn preview_worker(shared: PreviewShared, config: Config, wake: Waker, done: Sender<Fetched>) {
        let (jobs, notify) = &*shared;
        loop {
            let job = {
                let mut queue = lock(jobs);
                loop {
                    if let Some(job) = queue.jobs.pop_front() {
                        break Some(job);
                    }
                    if queue.closed {
                        break None;
                    }
                    queue = notify
                        .wait(queue)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
            };
            let Some((request, tag, extra)) = job else {
                return;
            };
            let result = client::native::http_send_with(&config, &request, &extra);
            if done.send((tag, result)).is_ok() {
                wake();
            }
        }
    }

    pub struct Host {
        commands: Sender<ws::Command>,
        outputs: Receiver<ws::Output>,
        config: Config,
        wake: Waker,
        fetched: (Sender<Fetched>, Receiver<Fetched>),
        media: (Sender<MediaFetched>, Receiver<MediaFetched>),
        streamed: (Sender<Streamed>, Receiver<Streamed>),
        previews: PreviewShared,
        /// A live link starts the socket thread. Tests that only need the composer enabled
        /// hold a quiet host and start no thread.
        live: bool,
        /// Whether workspace HTTP may go in plaintext on this route (`host_plaintext`).
        plaintext: crate::host_plaintext::PlaintextGate,
        /// The Connect edge header every HTTP request on a relay route carries (`relay_auth`).
        relay_auth: Option<crate::relay_auth::HeaderPair>,
        /// Workspace requests sent through the `/ws` link instead of the relay
        /// (`host_socket_http`).
        socket: crate::host_socket_http::SocketHttp,
    }

    impl Host {
        pub fn client_id(&self) -> &str {
            &self.config.client_instance_id
        }

        /// Whether the route forwards plaintext workspace HTTP, set before anything is sent.
        pub fn set_plaintext_http(&mut self, verdict: crate::host_plaintext::PlaintextHttp) {
            crate::host_plaintext::set_verdict(self, verdict);
        }

        pub fn plaintext_http(&self) -> crate::host_plaintext::PlaintextHttp {
            self.plaintext.verdict()
        }

        /// A fleet list's verdict for this live route (`PlaintextGate::fleet_update`).
        pub fn fleet_plaintext_http(&mut self, verdict: crate::host_plaintext::PlaintextHttp) {
            crate::host_plaintext::fleet_verdict(self, verdict);
        }

        /// The Connect edge header for this route, `None` off a relay or for another issuer.
        pub fn set_relay_auth(&mut self, auth: Option<crate::relay_auth::HeaderPair>) {
            if self.relay_auth != auth {
                self.plaintext.connect_session_changed();
            }
            self.relay_auth = auth;
        }

        pub fn relay_auth(&self) -> Option<&crate::relay_auth::HeaderPair> {
            self.relay_auth.as_ref()
        }

        fn extra_headers(&self) -> Vec<(String, String)> {
            self.relay_auth.iter().cloned().collect()
        }

        pub fn connect(config: Config, wake: Waker) -> Host {
            Self::connect_with_race(config, wake, None)
        }

        pub fn connect_with_race(
            config: Config,
            wake: Waker,
            race: Option<client::raced_ws::RouteRaceConfig>,
        ) -> Host {
            let (commands, inbox) = mpsc::channel::<ws::Command>();
            let (outbox, outputs) = mpsc::channel();
            let url = config.base_url.clone();
            let (link_config, link_wake) = (config.clone(), wake.clone());
            thread::Builder::new()
                .name("troupe-ws".into())
                .spawn(move || {
                    let machine =
                        client::raced_ws::RacingWsClient::new(ws::WsClient::new(link_config), race);
                    let mut driver = Driver::new(machine);
                    driver.start();
                    loop {
                        loop {
                            match inbox.try_recv() {
                                Ok(command) => driver.command(command),
                                Err(TryRecvError::Empty) => break,
                                Err(TryRecvError::Disconnected) => {
                                    driver.stop();
                                    return;
                                }
                            }
                        }
                        let mut woke = false;
                        let mut wait = SLICE;
                        while let Some(output) = driver.next(wait) {
                            if outbox.send(output).is_err() {
                                return;
                            }
                            woke = true;
                            wait = Duration::ZERO;
                        }
                        if woke {
                            link_wake();
                        }
                    }
                })
                .expect("spawn the /ws thread");
            let fetched = mpsc::channel();
            let previews = PreviewShared::default();
            let mut workers = 0;
            for n in 0..crate::link_previews::MAX_INFLIGHT {
                let (shared, worker_config, worker_wake, worker_done) = (
                    previews.clone(),
                    config.clone(),
                    wake.clone(),
                    fetched.0.clone(),
                );
                match thread::Builder::new()
                    .name(format!("troupe-link-preview-{n}"))
                    .spawn(move || preview_worker(shared, worker_config, worker_wake, worker_done))
                {
                    Ok(_) => workers += 1,
                    Err(e) => log::warn!("[app] could not start a link preview worker: {e}"),
                }
            }
            if workers == 0 {
                lock(&(previews.0)).closed = true;
            }
            log::info!("[app] connecting to {url}");
            Host {
                commands,
                outputs,
                config,
                wake,
                fetched,
                media: mpsc::channel(),
                streamed: mpsc::channel(),
                previews,
                live: true,
                plaintext: Default::default(),
                relay_auth: None,
                socket: Default::default(),
            }
        }

        /// A host object that starts no socket thread and sends no HTTP. Tests use it so the
        /// composer field is enabled (`host` is set) without opening a connection.
        #[cfg(test)]
        pub fn quiet() -> Host {
            let previews = PreviewShared::default();
            lock(&previews.0).closed = true;
            Host {
                commands: mpsc::channel().0,
                outputs: mpsc::channel().1,
                config: Config {
                    base_url: "http://127.0.0.1:9".into(),
                    token: None,
                    device_id: "test".into(),
                    client_instance_id: "test".into(),
                    seed: 1,
                    host_local: None,
                    device: None,
                },
                wake: std::sync::Arc::new(|| {}),
                fetched: mpsc::channel(),
                media: mpsc::channel(),
                streamed: mpsc::channel(),
                previews,
                live: false,
                plaintext: Default::default(),
                relay_auth: None,
                socket: Default::default(),
            }
        }

        /// Hands `fetched` to the next [`Host::fetched`], as a reply would. Tests answer a quiet
        /// host's requests with it.
        #[cfg(test)]
        pub fn answer(&self, fetched: Fetched) {
            let _ = self.fetched.0.send(fetched);
        }

        /// GETs `path` off the window's thread; the answer comes back through [`Host::fetched`].
        pub fn fetch(&mut self, path: String, tag: Fetch) {
            self.request(HttpRequest::get(&path), tag);
        }

        /// Sends `request` off the window's thread; the answer comes back through
        /// [`Host::fetched`].
        pub fn request(&mut self, request: HttpRequest, tag: Fetch) {
            crate::host_plaintext::admit(self, Held::Request(request, tag));
        }

        pub fn fetched(&mut self) -> Vec<Fetched> {
            let fetched = self.fetched.1.try_iter().collect();
            crate::host_plaintext::receive(self, fetched)
        }

        /// POSTs `request` to a streaming route off the window's thread: each frame comes back
        /// through [`Host::streamed`] as it arrives, the outcome through [`Host::fetched`].
        pub fn stream(&mut self, request: HttpRequest, tag: Fetch) {
            crate::host_plaintext::admit(self, Held::Stream(request, tag));
        }

        pub fn streamed(&mut self) -> Vec<Streamed> {
            self.streamed.1.try_iter().collect()
        }

        /// Reads `path`'s raw bytes off the window's thread; they come back through
        /// [`Host::media_fetched`].
        pub fn fetch_bytes(&mut self, path: String) {
            crate::host_plaintext::admit(self, Held::Media(path));
        }

        /// Fetches a chat video's `https:` address, capped at the host's video limit. The bytes
        /// come back through [`Host::media_fetched`] under the address.
        pub fn fetch_web_video(&mut self, url: String) {
            self.fetch_web(url, model::editor::media::MediaKind::Video.max_bytes());
        }

        /// Fetches a chat image's `https:` address; the bytes come back through
        /// [`Host::media_fetched`] under the address.
        pub fn fetch_web_image(&mut self, url: String) {
            self.fetch_web(url, client::native::MAX_IMAGE_BYTES);
        }

        fn fetch_web(&mut self, url: String, max_bytes: u64) {
            if !self.live {
                return;
            }
            let (wake, done) = (self.wake.clone(), self.media.0.clone());
            let asked = url.clone();
            let spawned = thread::Builder::new().name("troupe-web-image".into()).spawn(move || {
                let result = client::native::http_get_https(&url, max_bytes);
                if result.is_err() {
                    // The error can name the address; it stays out of the log.
                    log::info!("[chat] a web image did not load");
                }
                if done.send((url, result)).is_ok() {
                    wake();
                }
            });
            if let Err(e) = spawned {
                log::warn!("[app] could not start a web image fetch: {e}");
                let _ = self.media.0.send((
                    asked,
                    Err(HttpError::Network(format!(
                        "could not start the fetch: {e}"
                    ))),
                ));
                (self.wake)();
            }
        }

        pub fn media_fetched(&mut self) -> Vec<MediaFetched> {
            let media = self.media.1.try_iter().collect();
            crate::host_plaintext::receive_media(self, media)
        }

        /// Hands `media` to the next [`Host::media_fetched`]. Tests answer media reads with it.
        #[cfg(test)]
        pub fn answer_media(&self, media: MediaFetched) {
            let _ = self.media.0.send(media);
        }

        /// The tag the current relay probe's answer carries. Tests answer the probe with it.
        #[cfg(test)]
        pub fn probe_tag(&self) -> Fetch {
            Fetch::RelayPlaintextProbe(self.plaintext.probe_generation())
        }

        pub fn send(&mut self, command: ws::Command) {
            if !self.live {
                return;
            }
            if self.commands.send(command).is_err() {
                log::warn!("[app] the /ws thread is gone; command dropped");
            }
        }

        pub fn drain(&mut self, _now: f64) -> Vec<ws::Output> {
            let outputs = self.outputs.try_iter().collect();
            // Bridged workspace replies (`host_socket_http`) join the HTTP queues.
            let (outputs, replies) = self.socket.intercept(outputs);
            for frame in replies.streamed {
                let _ = self.streamed.0.send(frame);
            }
            for fetched in replies.fetched {
                let _ = self.fetched.0.send(fetched);
            }
            for media in replies.media {
                let _ = self.media.0.send(media);
            }
            outputs
        }
    }

    impl crate::host_plaintext::GatedHost for Host {
        fn gate(&mut self) -> &mut crate::host_plaintext::PlaintextGate {
            &mut self.plaintext
        }
        fn send_request(&mut self, request: HttpRequest, tag: Fetch) {
            if !self.live {
                return;
            }
            if matches!(&tag, Fetch::LinkPreview(_)) {
                let (jobs, notify) = &*self.previews;
                let mut queue = lock(jobs);
                if queue.closed {
                    let _ = self.fetched.0.send((
                        tag,
                        Err(HttpError::Network("the preview workers stopped".to_owned())),
                    ));
                    (self.wake)();
                } else {
                    queue.jobs.push_back((request, tag, self.extra_headers()));
                    notify.notify_all();
                }
                return;
            }
            let (config, wake, done) = (
                self.config.clone(),
                self.wake.clone(),
                self.fetched.0.clone(),
            );
            let failed = tag.clone();
            let extra = self.extra_headers();
            let spawned = thread::Builder::new().name("troupe-http".into()).spawn(move || {
                let result = if bare_health(&tag) {
                    client::native::http_get_bytes_with(&config, "/health", &extra)
                        .and_then(|bytes| decode_bare_health(&bytes))
                } else {
                    client::native::http_send_with(&config, &request, &extra)
                };
                if done.send((tag, result)).is_ok() {
                    wake();
                }
            });
            if let Err(e) = spawned {
                log::warn!("[app] could not start an HTTP read: {e}");
                let _ = self.fetched.0.send((
                    failed,
                    Err(HttpError::Network(format!("could not start the read: {e}"))),
                ));
                (self.wake)();
            }
        }
        fn send_stream(&mut self, request: HttpRequest, tag: Fetch) {
            if !self.live {
                return;
            }
            let (config, wake, done) = (
                self.config.clone(),
                self.wake.clone(),
                self.fetched.0.clone(),
            );
            let frames = self.streamed.0.clone();
            let failed = tag.clone();
            let extra = self.extra_headers();
            let spawned = thread::Builder::new()
                .name("troupe-http-stream".into())
                .spawn(move || {
                    let frame_tag = tag.clone();
                    let frame_wake = wake.clone();
                    let mut on_frame = move |frame: Value| {
                        if frames.send((frame_tag.clone(), frame)).is_ok() {
                            frame_wake();
                        }
                    };
                    let result =
                        client::native::http_send_ndjson_with(&config, &request, &extra, &mut on_frame);
                    if done.send((tag, result)).is_ok() {
                        wake();
                    }
                });
            if let Err(e) = spawned {
                log::warn!("[app] could not start a streamed request: {e}");
                let _ = self.fetched.0.send((
                    failed,
                    Err(HttpError::Network(format!(
                        "could not start the request: {e}"
                    ))),
                ));
                (self.wake)();
            }
        }
        fn send_media(&mut self, path: String) {
            if !self.live {
                return;
            }
            let (config, wake, done) =
                (self.config.clone(), self.wake.clone(), self.media.0.clone());
            let asked = path.clone();
            let extra = self.extra_headers();
            let spawned = thread::Builder::new()
                .name("troupe-media".into())
                .spawn(move || {
                    let result = client::native::http_get_bytes_with(&config, &raw_path(&path), &extra);
                    if done.send((path, result)).is_ok() {
                        wake();
                    }
                });
            if let Err(e) = spawned {
                log::warn!("[app] could not start a media read: {e}");
                let _ = self.media.0.send((
                    asked,
                    Err(HttpError::Network(format!("could not start the read: {e}"))),
                ));
                (self.wake)();
            }
        }
        fn send_web_image(&mut self, url: String) {
            // Native fetches a chat image's address directly, never through the relay.
            self.fetch_web(url, client::native::MAX_IMAGE_BYTES);
        }
        fn push_refused(&mut self, tag: Fetch, refusal: HttpError) {
            let _ = self.fetched.0.send((tag, Err(refusal)));
            (self.wake)();
        }
        fn push_media_refused(&mut self, path: String, refusal: HttpError) {
            let _ = self.media.0.send((path, Err(refusal)));
            (self.wake)();
        }
        fn socket_http(&mut self) -> Option<&mut crate::host_socket_http::SocketHttp> {
            if self.live { Some(&mut self.socket) } else { None }
        }
        fn send_socket_call(&mut self, call: client::CallId, payload: Value) {
            self.send(ws::Command::Call {
                call,
                kind: troupe_protocol::ws::WsRequestType::HttpInvoke,
                payload,
                ledgered: false,
            });
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            let (jobs, notify) = &*self.previews;
            lock(jobs).closed = true;
            notify.notify_all();
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::cell::RefCell;
    use std::rc::Rc;

    use client::Event;
    use client::web::WebDriver;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    use super::*;
    use crate::host_plaintext::Held;

    pub struct Host {
        driver: WebDriver<client::raced_ws::RacingWsClient>,
        queued: Vec<ws::Command>,
        started: bool,
        wake: Waker,
        /// The wake time a `setTimeout` is already armed for.
        armed: Option<f64>,
        config: Config,
        fetched: Rc<RefCell<Vec<Fetched>>>,
        media: Rc<RefCell<Vec<MediaFetched>>>,
        streamed: Rc<RefCell<Vec<Streamed>>>,
        /// Whether workspace HTTP may go in plaintext on this route (`host_plaintext`).
        plaintext: crate::host_plaintext::PlaintextGate,
        /// The Connect edge header every HTTP request on a relay route carries (`relay_auth`).
        relay_auth: Option<crate::relay_auth::HeaderPair>,
        /// Workspace requests sent through the `/ws` link instead of the relay
        /// (`host_socket_http`).
        socket: crate::host_socket_http::SocketHttp,
    }

    impl Host {
        pub fn client_id(&self) -> &str {
            &self.config.client_instance_id
        }

        /// Whether the route forwards plaintext workspace HTTP, set before anything is sent.
        pub fn set_plaintext_http(&mut self, verdict: crate::host_plaintext::PlaintextHttp) {
            crate::host_plaintext::set_verdict(self, verdict);
        }

        pub fn plaintext_http(&self) -> crate::host_plaintext::PlaintextHttp {
            self.plaintext.verdict()
        }

        /// A fleet list's verdict for this live route (`PlaintextGate::fleet_update`).
        pub fn fleet_plaintext_http(&mut self, verdict: crate::host_plaintext::PlaintextHttp) {
            crate::host_plaintext::fleet_verdict(self, verdict);
        }

        /// The Connect edge header for this route, `None` off a relay or for another issuer.
        pub fn set_relay_auth(&mut self, auth: Option<crate::relay_auth::HeaderPair>) {
            if self.relay_auth != auth {
                self.plaintext.connect_session_changed();
            }
            self.relay_auth = auth;
        }

        pub fn relay_auth(&self) -> Option<&crate::relay_auth::HeaderPair> {
            self.relay_auth.as_ref()
        }

        fn extra_headers(&self) -> Vec<(String, String)> {
            self.relay_auth.iter().cloned().collect()
        }

        pub fn connect(config: Config, wake: Waker) -> Host {
            Self::connect_with_race(config, wake, None)
        }

        pub fn connect_with_race(
            config: Config,
            wake: Waker,
            race: Option<client::raced_ws::RouteRaceConfig>,
        ) -> Host {
            log::info!("[app] connecting to {}", config.base_url);
            let notify = wake.clone();
            Host {
                driver: WebDriver::new(
                    client::raced_ws::RacingWsClient::new(ws::WsClient::new(config.clone()), race),
                    Rc::new(move || notify()),
                ),
                queued: Vec::new(),
                started: false,
                wake,
                armed: None,
                config,
                fetched: Rc::default(),
                media: Rc::default(),
                streamed: Rc::default(),
                plaintext: Default::default(),
                relay_auth: None,
                socket: Default::default(),
            }
        }

        /// GETs `path` with the page's `fetch`; the answer comes back through [`Host::fetched`].
        pub fn fetch(&mut self, path: String, tag: Fetch) {
            self.request(HttpRequest::get(&path), tag);
        }

        /// Sends `request` with the page's `fetch`; the answer comes back through
        /// [`Host::fetched`].
        pub fn request(&mut self, request: HttpRequest, tag: Fetch) {
            crate::host_plaintext::admit(self, Held::Request(request, tag));
        }

        pub fn fetched(&mut self) -> Vec<Fetched> {
            let fetched = std::mem::take(&mut *self.fetched.borrow_mut());
            crate::host_plaintext::receive(self, fetched)
        }

        /// POSTs `request` to a streaming route with the page's `fetch`: each frame comes back
        /// through [`Host::streamed`] as it arrives, the outcome through [`Host::fetched`].
        pub fn stream(&mut self, request: HttpRequest, tag: Fetch) {
            crate::host_plaintext::admit(self, Held::Stream(request, tag));
        }

        pub fn streamed(&mut self) -> Vec<Streamed> {
            std::mem::take(&mut *self.streamed.borrow_mut())
        }

        /// Reads `path`'s raw bytes with the page's `fetch`; they come back through
        /// [`Host::media_fetched`].
        pub fn fetch_bytes(&mut self, path: String) {
            crate::host_plaintext::admit(self, Held::Media(path));
        }

        pub fn media_fetched(&mut self) -> Vec<MediaFetched> {
            let media = std::mem::take(&mut *self.media.borrow_mut());
            crate::host_plaintext::receive_media(self, media)
        }

        /// Fetches a chat image's `https:` address through the server, so the page's `fetch`
        /// stays same-origin and an image host without CORS headers still shows. The address
        /// is workspace data, so on a relay it waits for the plaintext verdict like any read.
        pub fn fetch_web_image(&mut self, url: String) {
            crate::host_plaintext::admit(self, Held::WebImage(url));
        }

        fn proxy_web_image(&mut self, url: String) {
            let (config, wake, done) = (self.config.clone(), self.wake.clone(), self.media.clone());
            let path = crate::chat_images::image_proxy_path(&url);
            let extra = self.extra_headers();
            wasm_bindgen_futures::spawn_local(async move {
                let result = client::web::http_get_bytes_with(&config, &path, &extra).await;
                if result.is_err() {
                    log::info!("[chat] a web image did not load");
                }
                done.borrow_mut().push((url, result));
                wake();
            });
        }

        pub fn send(&mut self, command: ws::Command) {
            self.queued.push(command);
            (self.wake)();
        }

        pub fn drain(&mut self, now: f64) -> Vec<ws::Output> {
            let mut outputs = Vec::new();
            if !self.started {
                self.started = true;
                outputs.extend(self.driver.pump(Some(Event::Start), now));
            }
            for command in std::mem::take(&mut self.queued) {
                outputs.extend(self.driver.pump(Some(Event::Command(command)), now));
            }
            outputs.extend(self.driver.pump(None, now));
            self.arm(now);
            // Bridged workspace replies (`host_socket_http`) join the HTTP queues.
            let (outputs, replies) = self.socket.intercept(outputs);
            self.fetched.borrow_mut().extend(replies.fetched);
            self.media.borrow_mut().extend(replies.media);
            self.streamed.borrow_mut().extend(replies.streamed);
            outputs
        }

        /// Wakes the page when the machine's next timer comes due.
        fn arm(&mut self, now: f64) {
            let Some(due) = self.driver.next_wake() else {
                return;
            };
            if self.armed.is_some_and(|armed| armed <= due && armed > now) {
                return;
            }
            self.armed = Some(due);
            let wake = self.wake.clone();
            let ms = ((due - now).max(0.0) * 1000.0).ceil() as i32 + 1;
            let fire = Closure::once_into_js(move || wake());
            if let Some(window) = web_sys::window()
                && let Err(e) = window
                    .set_timeout_with_callback_and_timeout_and_arguments_0(fire.unchecked_ref(), ms)
            {
                log::warn!("[app] setTimeout failed: {e:?}");
            }
        }
    }

    impl crate::host_plaintext::GatedHost for Host {
        fn gate(&mut self) -> &mut crate::host_plaintext::PlaintextGate {
            &mut self.plaintext
        }
        fn send_request(&mut self, request: HttpRequest, tag: Fetch) {
            let (config, wake, done) =
                (self.config.clone(), self.wake.clone(), self.fetched.clone());
            let extra = self.extra_headers();
            wasm_bindgen_futures::spawn_local(async move {
                let result = if bare_health(&tag) {
                    client::web::http_get_bytes_with(&config, "/health", &extra)
                        .await
                        .and_then(|bytes| decode_bare_health(&bytes))
                } else {
                    client::web::http_send_with(&config, &request, &extra).await
                };
                done.borrow_mut().push((tag, result));
                wake();
            });
        }
        fn send_stream(&mut self, request: HttpRequest, tag: Fetch) {
            let (config, wake, done) =
                (self.config.clone(), self.wake.clone(), self.fetched.clone());
            let frames = self.streamed.clone();
            let extra = self.extra_headers();
            wasm_bindgen_futures::spawn_local(async move {
                let frame_tag = tag.clone();
                let frame_wake = wake.clone();
                let on_frame = move |frame: Value| {
                    frames.borrow_mut().push((frame_tag.clone(), frame));
                    frame_wake();
                };
                let result =
                    client::web::http_send_ndjson_with(&config, &request, &extra, on_frame).await;
                done.borrow_mut().push((tag, result));
                wake();
            });
        }
        fn send_media(&mut self, path: String) {
            let (config, wake, done) = (self.config.clone(), self.wake.clone(), self.media.clone());
            let extra = self.extra_headers();
            wasm_bindgen_futures::spawn_local(async move {
                let result = client::web::http_get_bytes_with(&config, &raw_path(&path), &extra).await;
                done.borrow_mut().push((path, result));
                wake();
            });
        }
        fn send_web_image(&mut self, url: String) {
            self.proxy_web_image(url);
        }
        fn push_refused(&mut self, tag: Fetch, refusal: HttpError) {
            self.fetched.borrow_mut().push((tag, Err(refusal)));
            (self.wake)();
        }
        fn push_media_refused(&mut self, path: String, refusal: HttpError) {
            self.media.borrow_mut().push((path, Err(refusal)));
            (self.wake)();
        }
        fn socket_http(&mut self) -> Option<&mut crate::host_socket_http::SocketHttp> {
            Some(&mut self.socket)
        }
        fn send_socket_call(&mut self, call: client::CallId, payload: Value) {
            self.send(ws::Command::Call {
                call,
                kind: troupe_protocol::ws::WsRequestType::HttpInvoke,
                payload,
                ledgered: false,
            });
        }
    }
}

pub use imp::Host;
