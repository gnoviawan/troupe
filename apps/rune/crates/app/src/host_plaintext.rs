//! Whether a route forwards plaintext workspace HTTP: React's relay E2EE guard
//! (`relayPlaintextAdmission` in `lib/ipc/http.ts`).
//!
//! An E2EE-only computer's Connect relay refuses plaintext HTTP, and the request's path, query
//! and body would still reach the relay, so workspace HTTP is not sent there. When the fleet
//! list does not say yet (a saved relay host right after start), the first workspace request
//! is held and one bare `GET /health` asks the relay. Only evidence of admission (a 2xx, which
//! the edge returns only after forwarding to the computer) allows plaintext, and a 403
//! `E2EE_ONLY` refuses it. Anything else (a 401 for an expired Connect session, another 403, a
//! 5xx, an unreadable reply, no reply) leaves it unknown: the held requests are refused locally
//! with a retryable error and the probe backs off; after a 401 they are refused as
//! `UNAUTHORIZED`, and a new Connect session lifts the back-off. A later `E2EE_ONLY` refusal of
//! any request still settles the route as refused, and the relay is asked again after
//! `REFUSED_TTL_MS` so E2EE-only turned off is honored too.
//!
//! A workspace request kept off the relay is not lost: `host_socket_http` sends it through
//! the end-to-end encrypted `/ws` link (`http.invoke`) when the link is live.

use client::http::{HttpError, HttpRequest};
use serde_json::Value;

use crate::host::{Fetch, bare_health};

/// How long a probe's `Allowed` stands (React's `RELAY_PLAINTEXT_ALLOWED_TTL_MS`). The owner
/// can turn E2EE-only on without changing the route, so the relay is asked again after this.
pub(crate) const ALLOWED_TTL_MS: f64 = 30_000.0;

/// How long the edge's `E2EE_ONLY` refusal stands (React's `RELAY_PLAINTEXT_REFUSED_TTL_MS`).
/// The owner can turn E2EE-only off without changing the route, so the relay is asked again.
pub(crate) const REFUSED_TTL_MS: f64 = 30_000.0;

/// What the Connect edge answers plaintext relay HTTP to an E2EE-only computer with.
pub(crate) const E2EE_ONLY_CODE: &str = "E2EE_ONLY";

/// React's `RELAY_ADMISSION_UNKNOWN_CODE`: a request held back because the relay has not
/// shown that it forwards plaintext yet.
pub(crate) const RELAY_ADMISSION_UNKNOWN_CODE: &str = "RELAY_ADMISSION_UNKNOWN";

/// The probe back-off after an inconclusive answer (React's `RELAY_PROBE_BACKOFF_*_MS`).
const PROBE_BACKOFF_MIN_MS: f64 = 2_000.0;
const PROBE_BACKOFF_MAX_MS: f64 = 60_000.0;

/// The retryable refusal a relay request gets while plaintext admission is unknown: nothing
/// of it is sent.
pub(crate) fn admission_unknown_refusal() -> HttpError {
    HttpError::Refused {
        status: 503,
        code: RELAY_ADMISSION_UNKNOWN_CODE.to_owned(),
        message: "Could not confirm that the Troupe Connect relay accepts this request yet; try again in a moment".to_owned(),
    }
}

/// The refusal a relay request gets after the probe was refused for the Connect session (401):
/// nothing of it is sent, and signing in again lifts it.
pub(crate) fn relay_unauthorized_refusal() -> HttpError {
    HttpError::Refused {
        status: 401,
        code: "UNAUTHORIZED".to_owned(),
        message: "Sign in to Troupe Connect again to reach this computer through the relay".to_owned(),
    }
}

/// The refusal an E2EE-only relay route gets instead of sending workspace HTTP: the request
/// (its path, query and body) never leaves this client in plaintext. Only the bare `/health`
/// probe goes.
pub(crate) fn e2ee_only_refusal() -> HttpError {
    HttpError::Refused {
        status: 403,
        code: E2EE_ONLY_CODE.to_owned(),
        message: "This computer only accepts end-to-end encrypted connections, so file and git actions are unavailable through the Troupe Connect relay".to_owned(),
    }
}

/// What is known about plaintext HTTP on the route (React's `RelayPlaintextHttp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaintextHttp {
    Allowed,
    Refused,
    /// A relay route the fleet list does not describe yet: ask it before sending.
    Unknown,
}

/// A request waiting for the probe's answer.
#[derive(Debug)]
pub(crate) enum Held {
    Request(HttpRequest, Fetch),
    Stream(HttpRequest, Fetch),
    /// A `GET /fs/raw` of this path.
    Media(String),
    /// A chat image's address, fetched through the host's image proxy
    /// (`GET /chat/image?url=...`): the address is workspace data the relay would see.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    WebImage(String),
}

impl Held {
    pub(crate) fn is_bare_health(&self) -> bool {
        match self {
            Held::Request(request, _) | Held::Stream(request, _) => bare_health(request),
            Held::Media(_) | Held::WebImage(_) => false,
        }
    }
}

/// What to do with one request.
#[derive(Debug)]
pub(crate) enum Admit {
    Send(Held),
    /// Kept off the relay, with the refusal to report.
    Refuse(Held, HttpError),
    /// Held until the probe answers; `probe` asks for the probe to be sent now.
    Hold {
        probe: bool,
    },
}

#[derive(Debug)]
pub(crate) struct PlaintextGate {
    verdict: PlaintextHttp,
    /// The route is no relay: it was set `Allowed`, and a relay never is. An `E2EE_ONLY` refusal
    /// then comes from a relay that the link left.
    is_direct: bool,
    held: Vec<Held>,
    probing: bool,
    /// When a probe's `Allowed` lapses back to `Unknown`.
    allowed_until_ms: Option<f64>,
    /// After an inconclusive probe: no new probe before this, and requests are refused.
    backoff_until_ms: Option<f64>,
    backoff_delay_ms: f64,
    /// The edge itself refused plaintext (`E2EE_ONLY`): a fleet list read earlier, or not yet
    /// up to date, does not lift it.
    refused_by_edge: bool,
    /// When the edge's refusal lapses back to `Unknown` and the relay is asked again.
    refused_until_ms: Option<f64>,
    /// The back-off follows a probe the edge answered 401 (an expired Connect session).
    backoff_unauthorized: bool,
    /// The probe a reply must answer: a new probe or newer verdict evidence moves it, so a
    /// superseded probe's late answer settles nothing.
    probe_generation: u64,
}

impl Default for PlaintextGate {
    fn default() -> Self {
        Self {
            verdict: PlaintextHttp::Allowed,
            is_direct: false,
            held: Vec::new(),
            probing: false,
            allowed_until_ms: None,
            backoff_until_ms: None,
            backoff_delay_ms: 0.0,
            refused_by_edge: false,
            refused_until_ms: None,
            backoff_unauthorized: false,
            probe_generation: 0,
        }
    }
}

/// The verdict a `/health` probe gives, `None` when it shows neither admission nor an
/// `E2EE_ONLY` refusal (an authentication refusal, another error status, no reply).
pub(crate) fn probe_verdict(result: &Result<Value, HttpError>) -> Option<PlaintextHttp> {
    match result {
        Ok(_) => Some(PlaintextHttp::Allowed),
        Err(HttpError::Refused {
            status: 403, code, ..
        }) if code == E2EE_ONLY_CODE => Some(PlaintextHttp::Refused),
        Err(_) => None,
    }
}

fn is_unauthorized(result: &Result<Value, HttpError>) -> bool {
    matches!(result, Err(HttpError::Refused { status: 401, .. }))
}

fn is_e2ee_only_refusal(result: &Result<Value, HttpError>) -> bool {
    matches!(result, Err(HttpError::Refused { status: 403, code, .. }) if code == E2EE_ONLY_CODE)
}

impl PlaintextGate {
    pub(crate) fn verdict(&self) -> PlaintextHttp {
        self.verdict
    }

    /// Set before anything is sent on the route. Requests held under `Unknown` are handed back to
    /// go by the new verdict; under `Unknown` again, they ask the relay again.
    pub(crate) fn set(&mut self, verdict: PlaintextHttp) -> Vec<Held> {
        self.verdict = verdict;
        self.is_direct = verdict == PlaintextHttp::Allowed;
        self.refused_by_edge = false;
        self.refused_until_ms = None;
        self.allowed_until_ms = None;
        // A probe still out was asked under the old evidence, so its answer settles nothing.
        self.probe_generation += 1;
        self.probing = false;
        self.clear_backoff();
        std::mem::take(&mut self.held)
    }

    /// A fleet list read while the route is in use. E2EE-only turned on refuses from here on;
    /// a listing without it only returns a fleet-made refusal to `Unknown` (the next request
    /// asks the relay). It never overrides what the edge answered: a refusal the edge gave
    /// stands, and a probe's `Allowed` stands until its TTL lapses. `None` when nothing changes.
    pub(crate) fn fleet_update(&mut self, verdict: PlaintextHttp) -> Option<Vec<Held>> {
        if verdict == self.verdict {
            return None;
        }
        if self.verdict == PlaintextHttp::Refused && self.refused_by_edge {
            log::info!("[app] kept the relay's own E2EE-only refusal over the fleet list");
            return None;
        }
        if verdict != PlaintextHttp::Refused && self.verdict == PlaintextHttp::Allowed {
            return None;
        }
        log::info!("[app] relay plaintext HTTP now {verdict:?} from the fleet list");
        Some(self.set(verdict))
    }

    fn clear_backoff(&mut self) {
        self.backoff_until_ms = None;
        self.backoff_delay_ms = 0.0;
        self.backoff_unauthorized = false;
    }

    /// The Connect session changed (signed in again, signed out): a back-off taken under the
    /// old session no longer holds, so the next request asks the relay again.
    pub(crate) fn connect_session_changed(&mut self) {
        if self.backoff_until_ms.is_some() {
            log::info!("[app] Connect session changed; lifting the relay probe back-off");
        }
        self.clear_backoff();
    }

    pub(crate) fn admit(&mut self, held: Held) -> Admit {
        self.admit_at(held, crate::ids::now_ms())
    }

    pub(crate) fn admit_at(&mut self, held: Held, now_ms: f64) -> Admit {
        if held.is_bare_health() {
            return Admit::Send(held);
        }
        if self.verdict == PlaintextHttp::Allowed
            && self.allowed_until_ms.is_some_and(|until| now_ms >= until)
        {
            log::info!("[app] relay plaintext HTTP verdict expired; asking the relay again");
            self.verdict = PlaintextHttp::Unknown;
            self.allowed_until_ms = None;
        }
        if self.verdict == PlaintextHttp::Refused
            && self.refused_by_edge
            && self.refused_until_ms.is_some_and(|until| now_ms >= until)
        {
            log::info!("[app] relay E2EE-only refusal expired; asking the relay again");
            self.verdict = PlaintextHttp::Unknown;
            self.refused_by_edge = false;
            self.refused_until_ms = None;
        }
        match self.verdict {
            PlaintextHttp::Allowed => Admit::Send(held),
            PlaintextHttp::Refused => Admit::Refuse(held, e2ee_only_refusal()),
            PlaintextHttp::Unknown
                if !self.probing && self.backoff_until_ms.is_some_and(|until| now_ms < until) =>
            {
                let refusal = if self.backoff_unauthorized {
                    relay_unauthorized_refusal()
                } else {
                    admission_unknown_refusal()
                };
                Admit::Refuse(held, refusal)
            }
            PlaintextHttp::Unknown => {
                self.held.push(held);
                let probe = !self.probing;
                if probe {
                    self.probe_generation += 1;
                }
                self.probing = true;
                Admit::Hold { probe }
            }
        }
    }

    /// The probe answered: settle the verdict and hand back what was held. An inconclusive
    /// answer keeps the verdict unknown and starts the back-off, so the held requests are
    /// refused when admitted again.
    #[cfg(test)]
    pub(crate) fn settle(&mut self, result: &Result<Value, HttpError>) -> Vec<Held> {
        self.settle_at(result, crate::ids::now_ms())
    }

    /// The probe the next `/health` answers.
    pub(crate) fn probe_generation(&self) -> u64 {
        self.probe_generation
    }

    /// A probe's answer: only the current probe settles the verdict. A superseded one (a newer
    /// verdict was set, or a newer probe went out) is ignored, except that its `E2EE_ONLY`
    /// refusal is still learned.
    pub(crate) fn settle_probe(&mut self, generation: u64, result: &Result<Value, HttpError>) -> Vec<Held> {
        self.settle_probe_at(generation, result, crate::ids::now_ms())
    }

    pub(crate) fn settle_probe_at(
        &mut self,
        generation: u64,
        result: &Result<Value, HttpError>,
        now_ms: f64,
    ) -> Vec<Held> {
        if generation != self.probe_generation || !self.probing {
            log::info!("[app] ignored a superseded relay plaintext probe answer");
            self.learn_at(result, now_ms);
            return Vec::new();
        }
        self.settle_at(result, now_ms)
    }

    /// A media reply (`/fs/raw`, the image proxy): its `E2EE_ONLY` refusal settles the route.
    pub(crate) fn learn_media(&mut self, result: &Result<Vec<u8>, HttpError>) {
        if let Err(err) = result {
            self.learn(&Err(err.clone()));
        }
    }

    pub(crate) fn settle_at(&mut self, result: &Result<Value, HttpError>, now_ms: f64) -> Vec<Held> {
        self.probing = false;
        self.allowed_until_ms = None;
        match probe_verdict(result) {
            Some(verdict) => {
                log::info!("[app] relay plaintext HTTP probe settled: {verdict:?}");
                self.verdict = verdict;
                self.refused_by_edge = verdict == PlaintextHttp::Refused;
                self.refused_until_ms = self.refused_by_edge.then_some(now_ms + REFUSED_TTL_MS);
                self.clear_backoff();
                if verdict == PlaintextHttp::Allowed {
                    self.allowed_until_ms = Some(now_ms + ALLOWED_TTL_MS);
                }
            }
            None => {
                // A refusal the relay gave while this probe was out is newer evidence than no
                // answer: it stands until it lapses.
                let refusal_stands =
                    self.refused_by_edge && self.refused_until_ms.is_some_and(|until| now_ms < until);
                if !refusal_stands {
                    self.verdict = PlaintextHttp::Unknown;
                }
                self.backoff_delay_ms = if self.backoff_delay_ms > 0.0 {
                    (self.backoff_delay_ms * 2.0).min(PROBE_BACKOFF_MAX_MS)
                } else {
                    PROBE_BACKOFF_MIN_MS
                };
                self.backoff_until_ms = Some(now_ms + self.backoff_delay_ms);
                self.backoff_unauthorized = is_unauthorized(result);
                log::warn!(
                    "[app] relay plaintext HTTP probe was inconclusive; workspace HTTP stays local for {} ms",
                    self.backoff_delay_ms
                );
            }
        }
        std::mem::take(&mut self.held)
    }

    /// Any reply on the route: an `E2EE_ONLY` refusal settles it as refused.
    pub(crate) fn learn(&mut self, result: &Result<Value, HttpError>) {
        self.learn_at(result, crate::ids::now_ms());
    }

    pub(crate) fn learn_at(&mut self, result: &Result<Value, HttpError>, now_ms: f64) {
        if !self.is_direct && is_e2ee_only_refusal(result) {
            if self.verdict != PlaintextHttp::Refused {
                log::warn!("[app] the relay refused plaintext HTTP; keeping workspace HTTP off it");
            }
            self.verdict = PlaintextHttp::Refused;
            self.refused_by_edge = true;
            self.refused_until_ms = Some(now_ms + REFUSED_TTL_MS);
            self.allowed_until_ms = None;
        }
    }
}

/// The two `Host`s (native and web) send, refuse and receive through this, so the gate's
/// order of operations is written once.
pub(crate) trait GatedHost {
    fn gate(&mut self) -> &mut PlaintextGate;
    /// Requests waiting for the `/ws` sign-in (`host_session_wait`).
    fn session_wait(&mut self) -> &mut crate::host_session_wait::SessionWait;
    fn send_request(&mut self, request: HttpRequest, tag: Fetch);
    fn send_stream(&mut self, request: HttpRequest, tag: Fetch);
    fn send_media(&mut self, path: String);
    /// Fetch a chat image's address through the host's image proxy.
    fn send_web_image(&mut self, url: String);
    fn push_refused(&mut self, tag: Fetch, refusal: HttpError);
    fn push_media_refused(&mut self, path: String, refusal: HttpError);
    /// The bridged calls of a live `/ws` link, `None` without one (`host_socket_http`).
    fn socket_http(&mut self) -> Option<&mut crate::host_socket_http::SocketHttp>;
    /// Send one `http.invoke` call on the `/ws` link.
    fn send_socket_call(&mut self, call: client::CallId, payload: Value);
}

/// Send, hold or refuse one request.
pub(crate) fn admit<H: GatedHost>(host: &mut H, held: Held) {
    let Some(held) = host.session_wait().hold(held) else {
        return;
    };
    match host.gate().admit(held) {
        Admit::Send(Held::Request(request, tag)) => host.send_request(request, tag),
        Admit::Send(Held::Stream(request, tag)) => host.send_stream(request, tag),
        Admit::Send(Held::Media(path)) => host.send_media(path),
        Admit::Send(Held::WebImage(url)) => host.send_web_image(url),
        Admit::Refuse(held, refusal) => {
            // A workspace request goes through the end-to-end encrypted `/ws` link instead.
            let Some(held) = crate::host_socket_http::bridge(host, held) else {
                return;
            };
            log::warn!("[app] kept workspace HTTP off the relay: {refusal}");
            match held {
                Held::Request(_, tag) | Held::Stream(_, tag) => host.push_refused(tag, refusal),
                Held::Media(path) | Held::WebImage(path) => host.push_media_refused(path, refusal),
            }
        }
        Admit::Hold { probe } => {
            if probe {
                log::info!("[app] asking the relay whether it forwards plaintext HTTP");
                let generation = host.gate().probe_generation();
                host.send_request(HttpRequest::get("/health"), Fetch::RelayPlaintextProbe(generation));
            }
        }
    }
}

/// Learn from media replies before the app sees them; each key and result is kept.
pub(crate) fn receive_media<H: GatedHost>(
    host: &mut H,
    media: Vec<crate::host::MediaFetched>,
) -> Vec<crate::host::MediaFetched> {
    for (_, result) in &media {
        host.gate().learn_media(result);
    }
    media
}

/// A fleet list's verdict for the live route (`PlaintextGate::fleet_update`).
pub(crate) fn fleet_verdict<H: GatedHost>(host: &mut H, verdict: PlaintextHttp) {
    if let Some(released) = host.gate().fleet_update(verdict) {
        for held in released {
            admit(host, held);
        }
    }
}

/// Set the route's verdict; requests held for it go by the new one.
pub(crate) fn set_verdict<H: GatedHost>(host: &mut H, verdict: PlaintextHttp) {
    for held in host.gate().set(verdict) {
        admit(host, held);
    }
}

/// Take the probe's answer out of `fetched` (the app never sees it), learn from the rest, and
/// send or refuse what the probe held.
pub(crate) fn receive<H: GatedHost>(
    host: &mut H,
    mut fetched: Vec<crate::host::Fetched>,
) -> Vec<crate::host::Fetched> {
    let mut released = Vec::new();
    fetched.retain(|(tag, result)| {
        if let Fetch::RelayPlaintextProbe(generation) = *tag {
            released.extend(host.gate().settle_probe(generation, result));
            false
        } else {
            host.gate().learn(result);
            true
        }
    });
    for held in released {
        admit(host, held);
    }
    fetched
}

#[cfg(test)]
#[path = "host_plaintext_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "host_plaintext_props_tests.rs"]
mod props_tests;
