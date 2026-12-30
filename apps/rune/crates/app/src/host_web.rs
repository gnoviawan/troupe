//! The web half of `host`: the page's `client::web::WebDriver`, pumped from `poll`, with a
//! `setTimeout` waking the page for the machine's next timer.

use std::cell::RefCell;
use std::rc::Rc;

use client::Event;
use client::web::WebDriver;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use super::*;
use crate::host_plaintext::Held;
use crate::host_session_backstop::Refused;

pub struct Host {
    driver: WebDriver<client::raced_ws::RacingWsClient>,
    queued: Vec<ws::Command>,
    started: bool,
    wake: Waker,
    /// The wake time a `setTimeout` is already armed for.
    armed: Option<f64>,
    config: Config,
    /// `config` at the address HTTP goes to now (`host_route`).
    http: Config,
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
    /// Requests HTTP could not authenticate, for the `/ws` backstop (`host_session_backstop`).
    refused: Rc<RefCell<Vec<Refused>>>,
    /// Whether the `/ws` link is signed in.
    link_live: bool,
    /// The page visibility the link was last told (`Command::Visibility`).
    hidden: bool,
    _visibility: Option<VisibilityListener>,
    /// Requests waiting for the `/ws` sign-in (`host_session_wait`).
    session_wait: crate::host_session_wait::SessionWait,
    /// What `session_wait` let go, for [`Host::send_released`].
    released: Vec<Held>,
    /// Whether HTTP moves to the address the `/ws` link's race chooses (`host_route`).
    follows_route: bool,
}

/// Runs a function on `visibilitychange`, also while the canvas draws nothing: `/ws` wakes the
/// page with it to hear a hide, a terminal link notes the time. Removed when the link goes.
pub(crate) struct VisibilityListener {
    document: web_sys::Document,
    on_change: Closure<dyn FnMut()>,
}

impl VisibilityListener {
    pub(crate) fn install(mut changed: impl FnMut() + 'static) -> Option<Self> {
        let document = web_sys::window()?.document()?;
        let on_change = Closure::<dyn FnMut()>::new(move || changed());
        document
            .add_event_listener_with_callback("visibilitychange", on_change.as_ref().unchecked_ref())
            .ok()?;
        Some(Self { document, on_change })
    }
}

impl Drop for VisibilityListener {
    fn drop(&mut self) {
        let _ = self
            .document
            .remove_event_listener_with_callback("visibilitychange", self.on_change.as_ref().unchecked_ref());
    }
}

pub(crate) fn page_hidden() -> bool {
    web_sys::window().and_then(|w| w.document()).is_some_and(|d| d.hidden())
}

impl Host {
    pub fn client_id(&self) -> &str {
        &self.config.client_instance_id
    }

    /// The computer and route this link was made for.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Whether HTTP moves to the address the `/ws` link's race chooses (`host_route`).
    pub fn follows_route(&self) -> bool {
        self.follows_route
    }

    /// The address HTTP goes to.
    pub fn address(&self) -> &str {
        &self.http.base_url
    }

    /// Sends the requests from here on to `base_url`, an address of the computer `host_id`.
    pub fn move_to(&mut self, host_id: &str, base_url: &str) {
        self.http.move_to(host_id, base_url);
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

    /// Where the page's error reporter sends its reports (`client::report_target`). It keeps them
    /// under the computer's id, else under the address this host was opened at.
    pub fn publish_report_target(&self) {
        let plaintext = self.plaintext_http() == crate::host_plaintext::PlaintextHttp::Allowed;
        let computer = client::host_pin::expected_host_id(&self.config).unwrap_or_else(|| self.config.base_url.clone());
        client::report_target::publish(&computer, &self.http, plaintext);
    }

    /// How long ago this host served the page. `None` for a page from elsewhere: Connect's web app,
    /// whose relay is a path of its own origin, or another computer. Also `None` after Back or in a
    /// restored tab: the browser then shows its stored copy, which can be from before an update.
    pub fn served_page_age_ms(&self) -> Option<f64> {
        if crate::chat_route::load_type().as_deref() == Some("back_forward") {
            return None;
        }
        let window = web_sys::window()?;
        if window.location().origin().ok()? != self.address().trim_end_matches('/') {
            return None;
        }
        // Not `performance.now()`, which can stop while the computer sleeps.
        Some((js_sys::Date::now() - window.performance()?.time_origin()).max(0.0))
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
        let visibility = VisibilityListener::install({
            let wake = wake.clone();
            move || wake()
        });
        let page_origin = crate::first_run_direct::page_origin();
        let follows_route =
            crate::host_route::follows_race(&config, race.is_some(), page_origin.as_deref());
        let may_move = follows_route && race.as_ref().is_some_and(|race| race.routes.len() > 1);
        let session_wait = crate::host_session_wait::SessionWait::for_link(&config, may_move);
        Host {
            driver: WebDriver::new(
                client::raced_ws::RacingWsClient::new(ws::WsClient::new(config.clone()), race),
                Rc::new(move || notify()),
            ),
            queued: Vec::new(),
            started: false,
            wake,
            armed: None,
            http: config.clone(),
            config,
            fetched: Rc::default(),
            media: Rc::default(),
            streamed: Rc::default(),
            plaintext: Default::default(),
            relay_auth: None,
            socket: Default::default(),
            refused: Rc::default(),
            link_live: false,
            hidden: false,
            _visibility: visibility,
            session_wait,
            released: Vec::new(),
            follows_route,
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
        self.resend_refused();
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

    /// Requests HTTP could not authenticate go over the `/ws` link, or report their refusal.
    fn resend_refused(&mut self) {
        let refused = std::mem::take(&mut *self.refused.borrow_mut());
        if !refused.is_empty() {
            let live = self.link_live;
            crate::host_session_backstop::resend(self, live, refused);
        }
    }

    pub fn media_fetched(&mut self) -> Vec<MediaFetched> {
        self.resend_refused();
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
        let (config, wake, done) = (self.http.clone(), self.wake.clone(), self.media.clone());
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

    /// When requests held for the `/ws` sign-in go regardless (`host_session_wait`).
    pub fn session_wait_due(&mut self, now: f64) -> Option<f64> {
        self.session_wait.due(now)
    }

    pub fn drain(&mut self, now: f64) -> Vec<ws::Output> {
        let mut outputs = Vec::new();
        if !self.started {
            self.started = true;
            outputs.extend(self.driver.pump(Some(Event::Start), now));
        }
        let hidden = page_hidden();
        if hidden != self.hidden {
            self.hidden = hidden;
            outputs.extend(self.driver.pump(Some(Event::Command(ws::Command::Visibility { hidden })), now));
        }
        for command in std::mem::take(&mut self.queued) {
            outputs.extend(self.driver.pump(Some(Event::Command(command)), now));
        }
        outputs.extend(self.driver.pump(None, now));
        self.arm(now);
        crate::host_session_backstop::track_link(&mut self.link_live, &outputs);
        self.released.extend(self.session_wait.follow(&outputs, now));
        // Bridged workspace replies (`host_socket_http`) join the HTTP queues.
        let (outputs, replies) = self.socket.intercept(outputs);
        self.fetched.borrow_mut().extend(replies.fetched);
        self.media.borrow_mut().extend(replies.media);
        self.streamed.borrow_mut().extend(replies.streamed);
        for (call, payload) in replies.calls {
            crate::host_plaintext::GatedHost::send_socket_call(self, call, payload);
        }
        outputs
    }

    /// Sends what the last [`Host::drain`] released, once its outputs are applied: one of them
    /// may have moved this host to another address.
    pub fn send_released(&mut self) {
        for held in std::mem::take(&mut self.released) {
            crate::host_plaintext::admit(self, held);
        }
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
    fn session_wait(&mut self) -> &mut crate::host_session_wait::SessionWait {
        &mut self.session_wait
    }
    fn send_request(&mut self, request: HttpRequest, tag: Fetch) {
        let (config, wake, done) =
            (self.http.clone(), self.wake.clone(), self.fetched.clone());
        let extra = self.extra_headers();
        let refused = self.refused.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = if bare_health(&request) {
                client::web::http_get_bytes_with(&config, "/health", &extra)
                    .await
                    .and_then(|bytes| decode_bare_health(&bytes))
            } else {
                client::web::http_send_with(&config, &request, &extra).await
            };
            let held_tag = tag.clone();
            crate::host_session_backstop::route(
                &config,
                result,
                || Held::Request(request, held_tag),
                |r| refused.borrow_mut().push(r),
                |result| done.borrow_mut().push((tag, result)),
            );
            wake();
        });
    }
    fn send_stream(&mut self, request: HttpRequest, tag: Fetch) {
        let (config, wake, done) =
            (self.http.clone(), self.wake.clone(), self.fetched.clone());
        let frames = self.streamed.clone();
        let extra = self.extra_headers();
        let refused = self.refused.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let frame_tag = tag.clone();
            let frame_wake = wake.clone();
            let on_frame = move |frame: Value| {
                frames.borrow_mut().push((frame_tag.clone(), frame));
                frame_wake();
            };
            let result =
                client::web::http_send_ndjson_with(&config, &request, &extra, on_frame).await;
            let held_tag = tag.clone();
            crate::host_session_backstop::route(
                &config,
                result,
                || Held::Stream(request, held_tag),
                |r| refused.borrow_mut().push(r),
                |result| done.borrow_mut().push((tag, result)),
            );
            wake();
        });
    }
    fn send_media(&mut self, path: String) {
        let (config, wake, done) = (self.http.clone(), self.wake.clone(), self.media.clone());
        let extra = self.extra_headers();
        let refused = self.refused.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let (on, headers) = (&config, extra.as_slice());
            let (path, result) = crate::media_read::read_windows(path, move |window| async move {
                client::web::http_get_window_with(on, &window, headers).await
            })
            .await;
            let held_path = path.clone();
            crate::host_session_backstop::route(
                &config,
                result,
                || Held::Media(held_path),
                |r| refused.borrow_mut().push(r),
                |result| done.borrow_mut().push((path, result)),
            );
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
