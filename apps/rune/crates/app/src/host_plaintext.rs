//! Whether a route forwards plaintext workspace HTTP: React's relay E2EE guard
//! (`relayRefusesPlaintextHttp` in `lib/ipc/http.ts`).
//!
//! An E2EE-only computer's Connect relay refuses plaintext HTTP, and the request's path, query
//! and body would still reach the relay, so workspace HTTP is not sent there. When the fleet
//! list does not say yet (a saved relay host right after start), the first workspace request
//! is held and one bare `GET /health` asks the relay. Any reply other than a 403 `E2EE_ONLY`
//! means the edge forwards plaintext; a network error leaves it to the edge, and a later
//! `E2EE_ONLY` refusal of any request still settles the route as refused.

use client::http::{HttpError, HttpRequest};
use serde_json::Value;

use crate::host::{Fetch, bare_health};

/// How long a probe's `Allowed` stands (React's `RELAY_PLAINTEXT_ALLOWED_TTL_MS`). The owner
/// can turn E2EE-only on without changing the route, so the relay is asked again after this.
pub(crate) const ALLOWED_TTL_MS: f64 = 30_000.0;

/// What the Connect edge answers plaintext relay HTTP to an E2EE-only computer with.
pub(crate) const E2EE_ONLY_CODE: &str = "E2EE_ONLY";

/// The refusal an E2EE-only relay route gets instead of sending workspace HTTP: the request
/// (its path, query and body) never leaves this client in plaintext. Only the bare `/health`
/// probe goes.
pub(crate) fn e2ee_only_refusal() -> HttpError {
    HttpError::Refused {
        status: 403,
        code: E2EE_ONLY_CODE.to_owned(),
        message: "This computer only accepts end-to-end encrypted connections.".to_owned(),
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
}

impl Held {
    fn is_bare_health(&self) -> bool {
        match self {
            Held::Request(_, tag) | Held::Stream(_, tag) => bare_health(tag),
            Held::Media(_) => false,
        }
    }
}

/// What to do with one request.
#[derive(Debug)]
pub(crate) enum Admit {
    Send(Held),
    Refuse(Held),
    /// Held until the probe answers; `probe` asks for the probe to be sent now.
    Hold {
        probe: bool,
    },
}

#[derive(Debug)]
pub(crate) struct PlaintextGate {
    verdict: PlaintextHttp,
    held: Vec<Held>,
    probing: bool,
    /// When a probe's `Allowed` lapses back to `Unknown`.
    allowed_until_ms: Option<f64>,
}

impl Default for PlaintextGate {
    fn default() -> Self {
        Self {
            verdict: PlaintextHttp::Allowed,
            held: Vec::new(),
            probing: false,
            allowed_until_ms: None,
        }
    }
}

/// The verdict a completed `/health` probe gives, `None` when it got no reply.
pub(crate) fn probe_verdict(result: &Result<Value, HttpError>) -> Option<PlaintextHttp> {
    match result {
        Ok(_) => Some(PlaintextHttp::Allowed),
        Err(HttpError::Refused {
            status: 403, code, ..
        }) if code == E2EE_ONLY_CODE => Some(PlaintextHttp::Refused),
        Err(HttpError::Refused { .. }) => Some(PlaintextHttp::Allowed),
        // `http_get_bytes` reports a non-envelope error status as `HTTP <status>`: a reply.
        Err(HttpError::Network(message)) if message.starts_with("HTTP ") => {
            Some(PlaintextHttp::Allowed)
        }
        Err(_) => None,
    }
}

fn is_e2ee_only_refusal(result: &Result<Value, HttpError>) -> bool {
    matches!(result, Err(HttpError::Refused { status: 403, code, .. }) if code == E2EE_ONLY_CODE)
}

impl PlaintextGate {
    pub(crate) fn verdict(&self) -> PlaintextHttp {
        self.verdict
    }

    /// Set before anything is sent on the route. Requests held under `Unknown` go by the new
    /// verdict when one is known.
    pub(crate) fn set(&mut self, verdict: PlaintextHttp) -> Vec<Held> {
        self.verdict = verdict;
        self.allowed_until_ms = None;
        if verdict == PlaintextHttp::Unknown {
            return Vec::new();
        }
        self.probing = false;
        std::mem::take(&mut self.held)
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
        match self.verdict {
            PlaintextHttp::Allowed => Admit::Send(held),
            PlaintextHttp::Refused => Admit::Refuse(held),
            PlaintextHttp::Unknown => {
                self.held.push(held);
                let probe = !self.probing;
                self.probing = true;
                Admit::Hold { probe }
            }
        }
    }

    /// The probe answered: settle the verdict and hand back what was held. With no reply the
    /// held requests go and the edge decides.
    pub(crate) fn settle(&mut self, result: &Result<Value, HttpError>) -> Vec<Held> {
        self.settle_at(result, crate::ids::now_ms())
    }

    pub(crate) fn settle_at(&mut self, result: &Result<Value, HttpError>, now_ms: f64) -> Vec<Held> {
        self.probing = false;
        self.allowed_until_ms = None;
        match probe_verdict(result) {
            Some(verdict) => {
                log::info!("[app] relay plaintext HTTP probe settled: {verdict:?}");
                self.verdict = verdict;
                if verdict == PlaintextHttp::Allowed {
                    self.allowed_until_ms = Some(now_ms + ALLOWED_TTL_MS);
                }
            }
            None => {
                log::warn!("[app] relay plaintext HTTP probe got no reply; the edge decides");
                self.verdict = PlaintextHttp::Allowed;
            }
        }
        std::mem::take(&mut self.held)
    }

    /// Any reply on the route: an `E2EE_ONLY` refusal settles it as refused.
    pub(crate) fn learn(&mut self, result: &Result<Value, HttpError>) {
        if self.verdict != PlaintextHttp::Refused && is_e2ee_only_refusal(result) {
            log::warn!("[app] the relay refused plaintext HTTP; keeping workspace HTTP off it");
            self.verdict = PlaintextHttp::Refused;
            self.allowed_until_ms = None;
        }
    }
}

/// The two `Host`s (native and web) send, refuse and receive through this, so the gate's
/// order of operations is written once.
pub(crate) trait GatedHost {
    fn gate(&mut self) -> &mut PlaintextGate;
    fn send_request(&mut self, request: HttpRequest, tag: Fetch);
    fn send_stream(&mut self, request: HttpRequest, tag: Fetch);
    fn send_media(&mut self, path: String);
    fn push_refused(&mut self, tag: Fetch, refusal: HttpError);
    fn push_media_refused(&mut self, path: String, refusal: HttpError);
}

/// Send, hold or refuse one request.
pub(crate) fn admit<H: GatedHost>(host: &mut H, held: Held) {
    match host.gate().admit(held) {
        Admit::Send(Held::Request(request, tag)) => host.send_request(request, tag),
        Admit::Send(Held::Stream(request, tag)) => host.send_stream(request, tag),
        Admit::Send(Held::Media(path)) => host.send_media(path),
        Admit::Refuse(held) => {
            log::warn!("[app] kept workspace HTTP off an E2EE-only relay");
            match held {
                Held::Request(_, tag) | Held::Stream(_, tag) => {
                    host.push_refused(tag, e2ee_only_refusal());
                }
                Held::Media(path) => host.push_media_refused(path, e2ee_only_refusal()),
            }
        }
        Admit::Hold { probe } => {
            if probe {
                log::info!("[app] asking the relay whether it forwards plaintext HTTP");
                host.send_request(HttpRequest::get("/health"), Fetch::RelayPlaintextProbe);
            }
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
        if *tag == Fetch::RelayPlaintextProbe {
            released.extend(host.gate().settle(result));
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
