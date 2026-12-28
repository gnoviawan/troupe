//! Signed HTTP device sessions: React's `lib/device-session.ts`.
//!
//! A host that authenticates this client by its device key (`Config::device`, no legacy token,
//! no host-local credential) admits HTTP only with a short-lived session bearer. The client
//! asks `POST /api/auth/session/challenge`, signs the nonce with the same device key the `/ws`
//! sign-in uses (the `http` carrier transcript), and trades it at `POST /api/auth/session` for a
//! bearer the host keeps for five minutes. The bearer is cached by the base URL that issued it,
//! reused until 30 s before it expires, and refreshed once when a request is refused with a 401
//! that is not a device-trust code; that request is then sent once more.
//!
//! A session is only ever sent to the base URL that issued it: the cache and the exchange
//! back-off are keyed by the config's normalized base URL ([`session_base`]), path included,
//! so two hosts behind one Connect relay origin never share a session, and the exchange and
//! the request both go to that base URL. The key also names the host the config is for, so two
//! hosts that had one address, as with a DHCP lease, never share one either. The bearer, the
//! credential and the signature are never logged.
//!
//! A challenge is signed only for the host the route is pinned to ([`crate::host_pin`]), and
//! concurrent requests for one base URL share one exchange ([`Exchange::guard`]).
//!
//! The flow is written once, as `async` over [`Exchange`]: the browser awaits real `fetch`es
//! and WebCrypto signing, while native's exchange is blocking, so its futures are always ready
//! and [`block_on`] drives them without an executor.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;

use serde_json::{Value, json};
use troupe_protocol::ws::AuthChallenge;

use crate::device::{
    DeviceKeyRecord, WEBCRYPTO_SIGNATURE_PENDING, device_refusal_kind, sign_device_challenge,
    transcript,
};
use crate::http::HttpError;
use crate::machine::Config;

pub const CHALLENGE_PATH: &str = "/api/auth/session/challenge";
pub const SESSION_PATH: &str = "/api/auth/session";
/// How long before its expiry a session is replaced (React's `REFRESH_MARGIN_MS`).
pub const REFRESH_MARGIN_MS: u64 = 30_000;
/// After an exchange fails for a reason other than device trust (a host without the session
/// routes, an expired Connect edge session, no credential for this host), requests go without
/// a session for this long instead of each asking again.
pub const EXCHANGE_BACKOFF_MS: u64 = 30_000;

/// One issued session. The bearer is a secret and never printed.
#[derive(Clone)]
struct Cached {
    bearer: String,
    refresh_at_ms: u64,
    /// The host that issued it, whose key a device-trust refusal of the bearer drops.
    host_id: String,
}

/// Sessions by the base URL that issued them and the host they are for ([`session_slot`]).
#[derive(Default)]
pub struct Sessions {
    by_base: Mutex<HashMap<String, Cached>>,
    /// When each base URL may be asked for a session again after a failed exchange.
    backoff: Mutex<HashMap<String, u64>>,
    /// The last exchange refusal by base URL, with when it came: requests that were already
    /// queued behind that exchange take it instead of each running their own.
    refused: Mutex<HashMap<String, (u64, HttpError)>>,
}

impl std::fmt::Debug for Sessions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sessions(..)")
    }
}

/// The process's sessions, shared by every request the transports send.
pub fn global() -> &'static Sessions {
    static SESSIONS: std::sync::OnceLock<Sessions> = std::sync::OnceLock::new();
    SESSIONS.get_or_init(Sessions::default)
}

/// How long the host's challenge lives (`src-tauri/src/web/auth/session.rs`): its `expiresAt`
/// minus this is the host's clock when it answered.
pub const CHALLENGE_TTL_MS: u64 = 30_000;

/// The transport the exchange runs on, bound to one base URL (and the Connect edge header on a
/// relay route).
pub trait Exchange {
    /// Held while one exchange for a session key runs, so concurrent requests for that key
    /// wait for it and share its session instead of each running their own.
    type Guard;
    fn guard(&self, key: &str) -> impl Future<Output = Self::Guard>;
    fn now_ms(&self) -> u64;
    /// `POST path` on the base URL with a JSON body: `(status, body)`, or a network error.
    fn post(&self, path: &str, body: Option<String>) -> impl Future<Output = Result<(u16, Vec<u8>), String>>;
    /// Sign `transcript` with a non-extractable platform key (the browser's WebCrypto key).
    fn sign_external(&self, public_spki: &str, transcript: &str) -> impl Future<Output = Option<String>>;
}

/// Whether `config` authenticates HTTP with a device session: a device-authenticated host
/// with no legacy token and no host-local credential. Every other config keeps its headers.
#[must_use]
pub fn uses_session(config: &Config) -> bool {
    config.device.is_some() && config.token.is_none() && config.host_local.is_none()
}

/// Whether `config`'s HTTP has to wait for the `/ws` sign-in before it can carry a session:
/// a device-session config with no enrolled credential for the host it is pinned to (or with
/// no pin, so the host is not known yet). Such a request would otherwise go out with no
/// bearer while `/ws` is still enrolling the device, and the host refuses it.
#[must_use]
pub fn awaits_enrollment(config: &Config) -> bool {
    if !uses_session(config) {
        return false;
    }
    let Some(device) = config.device.as_ref() else {
        return false;
    };
    crate::host_pin::expected_host_id(config).is_none_or(|host| !device.has_stored_credential_for(&host))
}

/// A device-trust or administrator refusal: its handling stays with the caller, and a session
/// refresh would not change it (React's `isDeviceTrustErrorCode`).
#[must_use]
pub fn is_device_trust_code(code: &str) -> bool {
    code == "REMOTE_POLICY_OFF" || device_refusal_kind(code).is_some()
}

/// A 401 whose code is not a device-trust code: the one refusal a fresh session may fix.
#[must_use]
pub fn is_session_refusal(error: &HttpError) -> bool {
    matches!(error, HttpError::Refused { status: 401, code, .. } if !is_device_trust_code(code))
}

/// The `Authorization` header a session bearer goes in.
#[must_use]
pub fn authorization(bearer: &str) -> (String, String) {
    ("Authorization".to_owned(), format!("Bearer {bearer}"))
}

/// The base URL's part of the key its sessions are cached under: the lowercase `http(s)` scheme and
/// authority plus the path without a trailing slash (query and fragment dropped). Relay routes
/// share the Connect origin and differ only by their `/v1/relay/<hostId>` path, so the path is
/// part of the key. `None` for another scheme or a URL with credentials.
#[must_use]
pub fn session_base(base_url: &str) -> Option<String> {
    let (scheme, rest) = base_url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = rest.find('/').map_or((rest, ""), |i| rest.split_at(i));
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{}{}", authority.to_ascii_lowercase(), path.trim_end_matches('/')))
}

/// What `config`'s session is cached under: its [`session_base`], and the host it is pinned to.
pub(crate) fn session_slot(config: &Config) -> Option<String> {
    let base = session_base(&config.base_url)?;
    Some(match crate::host_pin::expected_host_id(config) {
        Some(host) => format!("{base} ({host})"),
        None => base,
    })
}

/// Send one request through `attempt`, which is handed the session bearer to send (or `None`
/// to send what the config carries). A device-session config gets a bearer first and, on a 401
/// that is not a device-trust code, one refreshed bearer and one more attempt.
pub async fn send<R, E, F, Fut>(
    sessions: &Sessions,
    config: &Config,
    exchange: &E,
    mut attempt: F,
) -> Result<R, HttpError>
where
    E: Exchange,
    F: FnMut(Option<String>) -> Fut,
    Fut: Future<Output = Result<R, HttpError>>,
{
    if !uses_session(config) {
        return attempt(None).await;
    }
    let Some(base) = session_slot(config) else {
        return attempt(None).await;
    };
    let Some(bearer) = sessions.bearer(config, &base, exchange, None).await? else {
        return attempt(None).await;
    };
    let first = attempt(Some(bearer.clone())).await;
    let code = match &first {
        Err(error @ HttpError::Refused { code, .. }) if is_session_refusal(error) => code.clone(),
        Err(HttpError::Refused { code, .. }) if is_device_trust_code(code) => {
            if let (Some(auth), Some(cached)) = (config.device.as_ref(), sessions.cached(&base)) {
                auth.refused(&cached.host_id, code);
            }
            sessions.forget(&base, Some(&bearer));
            return first;
        }
        _ => return first,
    };
    log::info!("[client] HTTP device session refused ({code}); refreshing it once");
    match sessions.bearer(config, &base, exchange, Some(&bearer)).await? {
        Some(next) => attempt(Some(next)).await,
        None => first,
    }
}

impl Sessions {
    fn cached(&self, base: &str) -> Option<Cached> {
        self.lock().get(base).cloned()
    }

    /// Drop `base`'s session (only the one that failed, when given).
    pub fn forget(&self, base: &str, failed: Option<&str>) {
        let mut sessions = self.lock();
        if failed.is_none_or(|bearer| sessions.get(base).is_some_and(|c| c.bearer == bearer)) {
            sessions.remove(base);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Cached>> {
        self.by_base.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn backoffs(&self) -> std::sync::MutexGuard<'_, HashMap<String, u64>> {
        self.backoff.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn refusals(&self) -> std::sync::MutexGuard<'_, HashMap<String, (u64, HttpError)>> {
        self.refused.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The refusal of an exchange that finished at or after `queued_at`, if any.
    fn refused_since(&self, base: &str, queued_at: u64) -> Option<HttpError> {
        self.refusals()
            .get(base)
            .filter(|(at, _)| *at >= queued_at)
            .map(|(_, error)| error.clone())
    }

    fn backing_off(&self, base: &str, now_ms: u64) -> bool {
        self.backoffs().get(base).is_some_and(|until| now_ms < *until)
    }

    /// A still-fresh session that is not `failed`.
    fn usable(&self, base: &str, now_ms: u64, failed: Option<&str>) -> Option<String> {
        self.cached(base)
            .filter(|c| now_ms < c.refresh_at_ms && failed.is_none_or(|f| f != c.bearer))
            .map(|c| c.bearer)
    }

    /// A session for `base`: the cached one while fresh, else a new one. `Ok(None)` sends
    /// without a bearer (no enrolled credential, or the exchange failed for another reason);
    /// a device-trust refusal of the exchange is the request's refusal.
    async fn bearer<E: Exchange>(
        &self,
        config: &Config,
        base: &str,
        exchange: &E,
        failed: Option<&str>,
    ) -> Result<Option<String>, HttpError> {
        if let Some(bearer) = self.usable(base, exchange.now_ms(), failed) {
            return Ok(Some(bearer));
        }
        let Some(auth) = config.device.as_ref() else {
            return Ok(None);
        };
        if !auth.has_stored_credential() {
            return Ok(None);
        }
        let queued_at = exchange.now_ms();
        let _guard = exchange.guard(base).await;
        // Another request may have refreshed it while this one waited.
        if let Some(bearer) = self.usable(base, exchange.now_ms(), failed) {
            return Ok(Some(bearer));
        }
        // Or been refused while this one waited.
        if let Some(error) = self.refused_since(base, queued_at) {
            return Err(error);
        }
        if self.backing_off(base, exchange.now_ms()) {
            return Ok(None);
        }
        let refresh = failed.is_some() || self.cached(base).is_some();
        self.forget(base, None);
        match self.issue(config, auth, base, exchange).await {
            Ok(issued) => {
                log::info!(
                    "[client] HTTP device session {} for host {} on {base}, expires at {}",
                    if refresh { "refreshed" } else { "issued" },
                    issued.host_id,
                    issued.expires_at_ms
                );
                let bearer = issued.cached.bearer.clone();
                self.lock().insert(base.to_owned(), issued.cached);
                self.backoffs().remove(base);
                self.refusals().remove(base);
                Ok(Some(bearer))
            }
            Err(Failure::Refused(error)) => {
                if let HttpError::Refused { code, .. } = &error {
                    log::warn!("[client] HTTP device session refused on {base}: {code}");
                }
                self.refusals().insert(base.to_owned(), (exchange.now_ms(), error.clone()));
                Err(error)
            }
            Err(Failure::Skipped(code)) => {
                log::warn!(
                    "[client] HTTP device session refresh failed on {base}: {code}; retrying in {} s",
                    EXCHANGE_BACKOFF_MS / 1000
                );
                self.backoffs().insert(base.to_owned(), exchange.now_ms() + EXCHANGE_BACKOFF_MS);
                Ok(None)
            }
            Err(Failure::NoCredential) => {
                self.backoffs().insert(base.to_owned(), exchange.now_ms() + EXCHANGE_BACKOFF_MS);
                Ok(None)
            }
        }
    }

    async fn issue<E: Exchange>(
        &self,
        config: &Config,
        auth: &crate::DeviceAuth,
        base: &str,
        exchange: &E,
    ) -> Result<Issued, Failure> {
        let asked_at = exchange.now_ms();
        let reply = post_json(exchange, CHALLENGE_PATH, None).await?;
        let host_id = text(&reply, "hostId").ok_or(Failure::Skipped("SESSION_CHALLENGE_INVALID".into()))?;
        let nonce = text(&reply, "nonce").ok_or(Failure::Skipped("SESSION_CHALLENGE_INVALID".into()))?;
        let expires_at = reply
            .get("expiresAt")
            .and_then(Value::as_u64)
            .ok_or(Failure::Skipped("SESSION_CHALLENGE_INVALID".into()))?;
        if !crate::host_pin::admits(config, &host_id, "HTTP session") {
            return Err(Failure::Skipped("SESSION_HOST_MISMATCH".into()));
        }
        let Some(record) = auth.enrolled_record(&host_id) else {
            log::info!("[client] no device credential for host {host_id} on {base}; HTTP goes without a session");
            return Err(Failure::NoCredential);
        };
        let body = session_request(exchange, &record, &host_id, &nonce, expires_at).await?;
        // The host's clock alone gives the lifetime: from when it issued the challenge to when
        // the session expires.
        let reply = match post_json(exchange, SESSION_PATH, Some(body.to_string())).await {
            Err(Failure::Refused(error)) => {
                // A revoked key is refused here on every request otherwise (#2983).
                if let HttpError::Refused { code, .. } = &error {
                    auth.refused(&host_id, code);
                }
                return Err(Failure::Refused(error));
            }
            other => other?,
        };
        let bearer = text(&reply, "session").ok_or(Failure::Skipped("SESSION_REPLY_INVALID".into()))?;
        let expires_at_ms = reply
            .get("expiresAt")
            .and_then(Value::as_u64)
            .ok_or(Failure::Skipped("SESSION_REPLY_INVALID".into()))?;
        let lifetime_ms = expires_at_ms.saturating_sub(expires_at.saturating_sub(CHALLENGE_TTL_MS));
        Ok(Issued {
            cached: Cached {
                bearer,
                refresh_at_ms: refresh_at(asked_at, lifetime_ms),
                host_id: host_id.clone(),
            },
            host_id,
            expires_at_ms,
        })
    }
}

/// When a session that lives `lifetime_ms` from `asked_at_ms` (this client's clock when it
/// asked for the challenge) is replaced: 30 s before it expires, or a fifth of its life for a
/// shorter one (React's `computeRefreshAt`). The lifetime is measured on the host's clock alone
/// (the session's `expiresAt` minus the challenge's issue time), so a client clock that is off
/// from the host's does not move the refresh point.
#[must_use]
pub fn refresh_at(asked_at_ms: u64, lifetime_ms: u64) -> u64 {
    asked_at_ms + lifetime_ms - REFRESH_MARGIN_MS.min(lifetime_ms / 5)
}

struct Issued {
    cached: Cached,
    host_id: String,
    expires_at_ms: u64,
}

enum Failure {
    /// A device-trust refusal: the request reports it.
    Refused(HttpError),
    /// Any other failure, by code: the request goes without a session.
    Skipped(String),
    NoCredential,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

async fn post_json<E: Exchange>(exchange: &E, path: &str, body: Option<String>) -> Result<Value, Failure> {
    let (status, bytes) = exchange.post(path, body).await.map_err(|_| Failure::Skipped("NETWORK".into()))?;
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Ok(value);
    }
    let code = text(&value, "code").unwrap_or_else(|| format!("HTTP_{status}"));
    if is_device_trust_code(&code) {
        let message = text(&value, "error").unwrap_or_else(|| code.clone());
        return Err(Failure::Refused(HttpError::Refused { status, code, message }));
    }
    Err(Failure::Skipped(code))
}

/// The signed `POST /api/auth/session` body for one challenge.
async fn session_request<E: Exchange>(
    exchange: &E,
    record: &DeviceKeyRecord,
    host_id: &str,
    nonce: &str,
    expires_at: u64,
) -> Result<Value, Failure> {
    let (Some(credential), Some(device_id)) = (&record.credential, &record.device_id) else {
        return Err(Failure::NoCredential);
    };
    let challenge = AuthChallenge {
        version: 2,
        host_id: host_id.to_owned(),
        public_spki: record.host_public_spki.clone().unwrap_or_default(),
        nonce: nonce.to_owned(),
        expires_at,
        carrier: "http".to_owned(),
    };
    let mut signature = sign_device_challenge(record, &challenge, credential)
        .map_err(|e| Failure::Skipped(format!("SIGN_{e:?}")))?;
    if signature == WEBCRYPTO_SIGNATURE_PENDING {
        let text = transcript(&challenge, credential, &record.public_spki);
        signature = exchange
            .sign_external(&record.public_spki, &text)
            .await
            .ok_or(Failure::Skipped("SIGN_UNAVAILABLE".into()))?;
    }
    Ok(json!({
        "deviceId": device_id,
        "credential": credential,
        "publicSpki": record.public_spki,
        "signature": signature,
        "nonce": nonce,
    }))
}

/// One exchange at a time per session key on a single-threaded runtime (the browser): a request
/// that finds its key's exchange running waits for it, then takes the session it stored.
#[derive(Default)]
pub struct LocalFlights {
    /// Keys with an exchange running, and the requests waiting on each.
    running: std::cell::RefCell<HashMap<String, Vec<std::task::Waker>>>,
}

impl LocalFlights {
    /// Wait until no exchange for `key` runs, then hold `key` until the guard drops.
    pub fn acquire(self: &std::rc::Rc<Self>, key: &str) -> impl Future<Output = LocalFlight> + use<> {
        let flights = std::rc::Rc::clone(self);
        let key = key.to_owned();
        std::future::poll_fn(move |cx| {
            let mut running = flights.running.borrow_mut();
            if let Some(waiters) = running.get_mut(&key) {
                waiters.push(cx.waker().clone());
                return std::task::Poll::Pending;
            }
            running.insert(key.clone(), Vec::new());
            std::task::Poll::Ready(LocalFlight { flights: std::rc::Rc::clone(&flights), key: key.clone() })
        })
    }
}

/// Holds one session key's exchange on a [`LocalFlights`].
pub struct LocalFlight {
    flights: std::rc::Rc<LocalFlights>,
    key: String,
}

impl Drop for LocalFlight {
    fn drop(&mut self) {
        let waiters = self.flights.running.borrow_mut().remove(&self.key).unwrap_or_default();
        for waker in waiters {
            waker.wake();
        }
    }
}

/// One exchange at a time per session key across native threads: a request that finds its
/// key's exchange running blocks until it ends. Other keys never wait on it.
#[cfg(not(target_arch = "wasm32"))]
pub struct ThreadFlight {
    key: String,
}

#[cfg(not(target_arch = "wasm32"))]
fn thread_flights() -> &'static (Mutex<std::collections::HashSet<String>>, std::sync::Condvar) {
    static FLIGHTS: std::sync::OnceLock<(Mutex<std::collections::HashSet<String>>, std::sync::Condvar)> =
        std::sync::OnceLock::new();
    FLIGHTS.get_or_init(Default::default)
}

#[cfg(not(target_arch = "wasm32"))]
impl ThreadFlight {
    #[must_use]
    pub fn acquire(key: &str) -> Self {
        let (running, done) = thread_flights();
        let mut running = running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while running.contains(key) {
            running = done.wait(running).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        running.insert(key.to_owned());
        Self { key: key.to_owned() }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for ThreadFlight {
    fn drop(&mut self) {
        let (running, done) = thread_flights();
        running.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&self.key);
        done.notify_all();
    }
}

/// Run a future whose every await is already ready (native's blocking exchange).
#[cfg(not(target_arch = "wasm32"))]
pub fn block_on<F: Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        std::thread::yield_now();
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "session_props_tests.rs"]
mod props_tests;
