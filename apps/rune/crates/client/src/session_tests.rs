//! The HTTP device session state machine against a fake host: literal headers, request counts
//! and the signed exchange body.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use serde_json::{Value, json};
use troupe_protocol::ws::AuthChallenge;

use super::*;
use crate::device::{MemoryDeviceStore, generate_device_key, transcript};
use crate::{Config, DeviceAuth, HostLocalCredential};

const HOST: &str = "host-1";
const A: &str = "https://a.example";
const B: &str = "https://b.example";
/// The host's session lifetime (`src-tauri/src/web/auth/session.rs`).
const TTL: u64 = 300_000;
const T0: u64 = 1_000_000;

/// One host behind one origin: it answers the exchange like `session.rs` (and checks the
/// device signature), and serves `GET /git/status` like the legacy-gated router.
struct FakeHost {
    origin: &'static str,
    now: Cell<u64>,
    /// Every exchange request, as `POST <url>`.
    exchanges: RefCell<Vec<String>>,
    /// Every workspace request's `Authorization` header.
    requests: RefCell<Vec<Option<(String, String)>>>,
    /// Sessions the host accepts, with their expiry.
    live: RefCell<Vec<(String, u64)>>,
    issued: Cell<u32>,
    /// What the exchange answers instead of a session (status, code).
    exchange_refusal: RefCell<Option<(u16, &'static str)>>,
    /// The challenge route is missing (an older host).
    no_session_route: Cell<bool>,
    /// What a workspace request answers instead of its route (status, code), every time.
    route_refusal: RefCell<Option<(u16, &'static str)>>,
    public_spki: String,
    /// The host id the challenge names (a relaying server names another host's).
    challenge_host: Cell<&'static str>,
    /// How far the host's clock runs ahead of the client's.
    server_ahead: Cell<u64>,
    /// Each exchange `POST` yields once before it answers, like a browser `fetch`.
    slow_posts: Cell<bool>,
    /// The browser build's single-flight (`web.rs`).
    flights: Rc<LocalFlights>,
}

impl FakeHost {
    fn new(origin: &'static str, public_spki: &str) -> Rc<Self> {
        Rc::new(Self {
            origin,
            now: Cell::new(T0),
            exchanges: RefCell::default(),
            requests: RefCell::default(),
            live: RefCell::default(),
            issued: Cell::new(0),
            exchange_refusal: RefCell::default(),
            no_session_route: Cell::new(false),
            route_refusal: RefCell::default(),
            public_spki: public_spki.to_owned(),
            challenge_host: Cell::new(HOST),
            server_ahead: Cell::new(0),
            slow_posts: Cell::new(false),
            flights: Rc::default(),
        })
    }

    fn json(status: u16, value: &Value) -> Result<(u16, Vec<u8>), String> {
        Ok((status, value.to_string().into_bytes()))
    }

    fn answer(&self, path: &str, body: Option<String>) -> Result<(u16, Vec<u8>), String> {
        self.exchanges.borrow_mut().push(format!("POST {}{path}", self.origin));
        if self.no_session_route.get() {
            return Ok((404, b"not found".to_vec()));
        }
        let now = self.now.get() + self.server_ahead.get();
        if path == CHALLENGE_PATH {
            return Self::json(200, &json!({"hostId": self.challenge_host.get(), "nonce": format!("n{now}"), "expiresAt": now + 30_000}));
        }
        assert_eq!(path, SESSION_PATH);
        if let Some((status, code)) = *self.exchange_refusal.borrow() {
            return Self::json(status, &json!({"success": false, "code": code, "error": code}));
        }
        let body: Value = serde_json::from_str(&body.expect("a session body")).expect("JSON");
        // The device signed the `http` carrier transcript of this nonce with its credential.
        let challenge = AuthChallenge {
            version: 2,
            host_id: self.challenge_host.get().into(),
            public_spki: String::new(),
            nonce: body["nonce"].as_str().unwrap().into(),
            expires_at: 0,
            carrier: "http".into(),
        };
        let text = transcript(&challenge, body["credential"].as_str().unwrap(), &self.public_spki);
        let spki = B64.decode(body["publicSpki"].as_str().unwrap()).unwrap();
        let signature = B64.decode(body["signature"].as_str().unwrap()).unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &spki[26..])
            .verify(text.as_bytes(), &signature)
            .expect("the session request carries a valid device signature");
        assert_eq!(body["deviceId"], "dev-1");
        self.issued.set(self.issued.get() + 1);
        let session = format!("s{}", self.issued.get());
        self.live.borrow_mut().push((session.clone(), now + TTL));
        Self::json(200, &json!({"session": session, "expiresAt": now + TTL}))
    }

    /// `GET /git/status` behind the legacy gate: a live session passes, nothing else does.
    fn route(&self, bearer: Option<String>) -> Result<Value, HttpError> {
        let header = bearer.as_deref().map(authorization);
        self.requests.borrow_mut().push(header);
        if let Some((status, code)) = *self.route_refusal.borrow() {
            return Err(HttpError::Refused { status, code: code.into(), message: code.into() });
        }
        let now = self.now.get() + self.server_ahead.get();
        let ok = bearer.is_some_and(|b| self.live.borrow().iter().any(|(s, exp)| *s == b && now < *exp));
        if ok {
            Ok(json!({"branch": "dev"}))
        } else {
            Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() })
        }
    }

    fn headers(&self) -> Vec<Option<(String, String)>> {
        self.requests.borrow().clone()
    }

    fn exchange_count(&self) -> usize {
        self.exchanges.borrow().len()
    }
}

impl Exchange for Rc<FakeHost> {
    type Guard = LocalFlight;
    fn guard(&self, key: &str) -> impl Future<Output = LocalFlight> {
        self.flights.acquire(key)
    }
    fn now_ms(&self) -> u64 {
        self.now.get()
    }
    fn post(&self, path: &str, body: Option<String>) -> impl Future<Output = Result<(u16, Vec<u8>), String>> {
        let mut yielded = !self.slow_posts.get();
        let host = Rc::clone(self);
        let path = path.to_owned();
        let mut body = Some(body);
        std::future::poll_fn(move |cx| {
            if !yielded {
                yielded = true;
                cx.waker().wake_by_ref();
                return std::task::Poll::Pending;
            }
            std::task::Poll::Ready(host.answer(&path, body.take().flatten()))
        })
    }
    fn sign_external(&self, _: &str, _: &str) -> impl Future<Output = Option<String>> {
        std::future::ready(None)
    }
}

/// A device that enrolled on `HOST`, and the device's public SPKI.
fn enrolled_device() -> (DeviceAuth, String) {
    enrolled_on(&[HOST])
}

/// A device that enrolled on each of `hosts` with one key, and the device's public SPKI.
fn enrolled_on(hosts: &[&str]) -> (DeviceAuth, String) {
    let store = Arc::new(MemoryDeviceStore::new());
    let mut record = generate_device_key().unwrap();
    record.host_public_spki = Some("host-key".into());
    record.credential = Some("cred-1".into());
    record.device_id = Some("dev-1".into());
    let spki = record.public_spki.clone();
    for host in hosts {
        store.install(host, record.clone());
    }
    (DeviceAuth::new(store), spki)
}

fn config(base_url: &str, device: Option<DeviceAuth>) -> Config {
    Config {
        base_url: base_url.into(),
        token: None,
        device_id: "install".into(),
        client_instance_id: "win".into(),
        seed: 1,
        expected_host_id: None,
        host_local: None,
        device,
    }
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn config_for(base_url: &str, device: Option<DeviceAuth>, expected: &str) -> Config {
    Config { expected_host_id: Some(expected.to_owned()), ..config(base_url, device) }
}

fn get_status(sessions: &Sessions, config: &Config, host: &Rc<FakeHost>) -> Result<Value, HttpError> {
    block_on(send(sessions, config, host, |bearer| std::future::ready(host.route(bearer))))
}

fn bearer(token: &str) -> Option<(String, String)> {
    Some(("Authorization".to_owned(), format!("Bearer {token}")))
}

#[test]
fn a_device_only_config_gets_a_session_and_sends_it_as_a_bearer() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    let sessions = Sessions::default();
    let result = get_status(&sessions, &config(A, Some(device)), &host);
    assert_eq!(result, Ok(json!({"branch": "dev"})));
    assert_eq!(
        *host.exchanges.borrow(),
        vec![
            "POST https://a.example/api/auth/session/challenge".to_owned(),
            "POST https://a.example/api/auth/session".to_owned(),
        ]
    );
    assert_eq!(host.headers(), vec![bearer("s1")]);
}

#[test]
fn a_session_is_reused_until_thirty_seconds_before_it_expires_then_refreshed() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    let sessions = Sessions::default();
    let config = config(A, Some(device));
    get_status(&sessions, &config, &host).unwrap();
    host.now.set(T0 + TTL - REFRESH_MARGIN_MS - 1);
    get_status(&sessions, &config, &host).unwrap();
    assert_eq!(host.exchange_count(), 2, "reused before the refresh point");
    host.now.set(T0 + TTL - REFRESH_MARGIN_MS);
    get_status(&sessions, &config, &host).unwrap();
    assert_eq!(host.exchange_count(), 4, "one new challenge and session at expiry minus 30 s");
    assert_eq!(host.headers(), vec![bearer("s1"), bearer("s1"), bearer("s2")]);
}

#[test]
fn a_plain_401_refreshes_once_and_retries_once() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    let sessions = Sessions::default();
    let config = config(A, Some(device));
    get_status(&sessions, &config, &host).unwrap();
    // The host restarted: it forgot every session it issued.
    host.live.borrow_mut().clear();
    assert_eq!(get_status(&sessions, &config, &host), Ok(json!({"branch": "dev"})));
    assert_eq!(host.headers(), vec![bearer("s1"), bearer("s1"), bearer("s2")]);
    assert_eq!(host.exchange_count(), 4);

    // A 401 that a fresh session does not fix is reported after exactly one retry.
    *host.route_refusal.borrow_mut() = Some((401, "UNAUTHORIZED"));
    let result = get_status(&sessions, &config, &host);
    assert!(matches!(result, Err(HttpError::Refused { status: 401, ref code, .. }) if code == "UNAUTHORIZED"));
    assert_eq!(host.headers()[3..], [bearer("s2"), bearer("s3")]);
    assert_eq!(host.exchange_count(), 6);
}

#[test]
fn device_trust_refusals_are_not_retried() {
    for code in ["DEVICE_REVOKED", "DEVICE_PENDING", "DEVICE_REJECTED", "AUTH_REVOKED"] {
        let (device, spki) = enrolled_device();
        let host = FakeHost::new(A, &spki);
        let sessions = Sessions::default();
        let config = config(A, Some(device));
        *host.route_refusal.borrow_mut() = Some((401, code));
        let result = get_status(&sessions, &config, &host);
        assert!(matches!(result, Err(HttpError::Refused { status: 401, code: ref got, .. }) if got == code), "{code}");
        assert_eq!(host.headers(), vec![bearer("s1")], "{code}: one attempt");
        assert_eq!(host.exchange_count(), 2, "{code}: no refresh");
    }
}

#[test]
fn a_device_trust_refusal_of_the_exchange_is_the_request_refusal() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    *host.exchange_refusal.borrow_mut() = Some((401, "DEVICE_REVOKED"));
    let result = get_status(&Sessions::default(), &config(A, Some(device)), &host);
    assert!(matches!(result, Err(HttpError::Refused { status: 401, ref code, .. }) if code == "DEVICE_REVOKED"));
    assert!(host.headers().is_empty(), "the request is not sent");
}

/// #2983: `HTTP device session refused on …: DEVICE_REVOKED` repeated for a day because the
/// revoked key stayed saved. The refusal drops it, so later requests stop asking.
#[test]
fn a_revoked_exchange_drops_the_key_and_stops_asking() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    let sessions = Sessions::default();
    let config = config(A, Some(device.clone()));
    *host.exchange_refusal.borrow_mut() = Some((401, "DEVICE_REVOKED"));
    let result = get_status(&sessions, &config, &host);
    assert!(matches!(result, Err(HttpError::Refused { ref code, .. }) if code == "DEVICE_REVOKED"));
    assert!(!device.has_stored_credential_for(HOST), "the revoked key is still saved");
    assert_eq!(host.exchange_count(), 2);
    host.now.set(T0 + 60_000);
    let _ = get_status(&sessions, &config, &host);
    host.now.set(T0 + 600_000);
    let _ = get_status(&sessions, &config, &host);
    assert_eq!(host.exchange_count(), 2, "no session is asked for with a dropped key");
}

#[test]
fn a_revoked_bearer_drops_the_key_and_a_pending_one_keeps_it() {
    for (code, kept) in [("DEVICE_REVOKED", false), ("AUTH_REVOKED", false), ("DEVICE_REJECTED", false), ("DEVICE_PENDING", true)] {
        let (device, spki) = enrolled_device();
        let host = FakeHost::new(A, &spki);
        let sessions = Sessions::default();
        *host.route_refusal.borrow_mut() = Some((401, code));
        let _ = get_status(&sessions, &config(A, Some(device.clone())), &host);
        assert_eq!(device.has_stored_credential_for(HOST), kept, "{code}");
    }
}

#[test]
fn a_session_never_goes_to_another_origin() {
    let (device, spki) = enrolled_device();
    let a = FakeHost::new(A, &spki);
    let b = FakeHost::new(B, &spki);
    // B is an older host without the session routes.
    b.no_session_route.set(true);
    let sessions = Sessions::default();
    get_status(&sessions, &config(A, Some(device.clone())), &a).unwrap();
    let result = get_status(&sessions, &config(B, Some(device)), &b);
    assert!(matches!(result, Err(HttpError::Refused { status: 401, .. })));
    assert_eq!(a.headers(), vec![bearer("s1")]);
    assert_eq!(b.headers(), vec![None], "B gets no bearer, A's least of all");
    assert!(b.exchanges.borrow().iter().all(|line| line.starts_with("POST https://b.example/")));
}

#[test]
fn two_relay_hosts_on_one_connect_origin_keep_separate_sessions() {
    const RELAY_A: &str = "https://connect.usetroupe.dev/v1/relay/host-a";
    const RELAY_B: &str = "https://connect.usetroupe.dev/v1/relay/host-b";
    let (device, spki) = enrolled_on(&["host-a", "host-b"]);
    let a = FakeHost::new(RELAY_A, &spki);
    let b = FakeHost::new(RELAY_B, &spki);
    a.challenge_host.set("host-a");
    b.challenge_host.set("host-b");
    // B's sessions are told apart from A's by their numbers: s101, s102, ...
    b.issued.set(100);
    let sessions = Sessions::default();
    let config_a = config(RELAY_A, Some(device.clone()));
    let config_b = config(RELAY_B, Some(device));
    for _ in 0..2 {
        assert_eq!(get_status(&sessions, &config_a, &a), Ok(json!({"branch": "dev"})));
        assert_eq!(get_status(&sessions, &config_b, &b), Ok(json!({"branch": "dev"})));
    }
    assert_eq!(a.headers(), vec![bearer("s1"), bearer("s1")], "A only ever gets its own session");
    assert_eq!(b.headers(), vec![bearer("s101"), bearer("s101")], "B only ever gets its own session");
    assert_eq!(a.exchange_count(), 2, "one exchange for A");
    assert_eq!(b.exchange_count(), 2, "one exchange for B");
    assert_eq!(
        *b.exchanges.borrow(),
        vec![
            format!("POST {RELAY_B}/api/auth/session/challenge"),
            format!("POST {RELAY_B}/api/auth/session"),
        ]
    );
}

/// An address can pass from one saved computer to another, as a DHCP lease does.
#[test]
fn two_computers_that_had_one_address_keep_separate_sessions() {
    let (device, spki) = enrolled_on(&["host-a", "host-b"]);
    let (a, b) = (FakeHost::new(A, &spki), FakeHost::new(A, &spki));
    a.challenge_host.set("host-a");
    b.challenge_host.set("host-b");
    b.issued.set(100);
    let config_a = config_for(A, Some(device.clone()), "host-a");
    let config_b = config_for(A, Some(device), "host-b");
    let sessions = Sessions::default();
    get_status(&sessions, &config_a, &a).unwrap();

    assert_eq!(get_status(&sessions, &config_b, &b), Ok(json!({"branch": "dev"})));
    assert_eq!(b.headers(), vec![bearer("s101")], "host-b never gets host-a's session");

    let sessions = Sessions::default();
    assert!(get_status(&sessions, &config_a, &b).is_err(), "host-b's challenge is not signed for host-a");
    let result = get_status(&sessions, &config_b, &b);
    assert_eq!(result, Ok(json!({"branch": "dev"})), "that failure holds only host-a back");
}

#[test]
fn legacy_token_and_host_local_configs_keep_their_own_headers() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    let sessions = Sessions::default();
    let mut legacy = config(A, Some(device.clone()));
    legacy.token = Some("legacy".into());
    let _ = get_status(&sessions, &legacy, &host);
    let mut local = config(A, Some(device));
    local.host_local = Some(HostLocalCredential::new(|| Some("local".to_owned())));
    let _ = get_status(&sessions, &local, &host);
    let _ = get_status(&sessions, &config(A, None), &host);
    assert_eq!(host.exchange_count(), 0);
    assert_eq!(host.headers(), vec![None, None, None]);
}

#[test]
fn a_device_without_a_credential_sends_no_exchange() {
    let host = FakeHost::new(A, "spki");
    let device = DeviceAuth::new(Arc::new(MemoryDeviceStore::new()));
    let _ = get_status(&Sessions::default(), &config(A, Some(device)), &host);
    assert_eq!(host.exchange_count(), 0);
    assert_eq!(host.headers(), vec![None]);
}

#[test]
fn a_failed_exchange_backs_off_instead_of_asking_on_every_request() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    host.no_session_route.set(true);
    let sessions = Sessions::default();
    let config = config(A, Some(device));
    let _ = get_status(&sessions, &config, &host);
    host.now.set(T0 + EXCHANGE_BACKOFF_MS - 1);
    let _ = get_status(&sessions, &config, &host);
    assert_eq!(host.exchange_count(), 1, "one challenge, then none during the back-off");
    host.no_session_route.set(false);
    host.now.set(T0 + EXCHANGE_BACKOFF_MS);
    assert_eq!(get_status(&sessions, &config, &host), Ok(json!({"branch": "dev"})));
    assert_eq!(host.headers(), vec![None, None, bearer("s1")]);
}

#[test]
fn session_keys_and_refresh_points() {
    assert_eq!(session_base("HTTPS://Host.Example:8443/x"), Some("https://host.example:8443/x".into()));
    assert_eq!(session_base("http://127.0.0.1:3001"), Some("http://127.0.0.1:3001".into()));
    assert_eq!(session_base("http://127.0.0.1:3001/"), Some("http://127.0.0.1:3001".into()));
    assert_eq!(
        session_base("https://Connect.UseTroupe.dev/v1/relay/host-a/?x=1#y"),
        Some("https://connect.usetroupe.dev/v1/relay/host-a".into())
    );
    assert_eq!(session_base("https://u:p@host"), None);
    assert_eq!(session_base("wss://host"), None);
    assert_eq!(refresh_at(0, TTL), TTL - REFRESH_MARGIN_MS);
    assert_eq!(refresh_at(0, 50_000), 40_000, "a short session refreshes at four fifths of its life");
}

/// The host a `send` signs for must be the host the route is pinned to: a server that relays
/// another host's challenge gets no signature, so it has nothing to replay to that host.
fn refused_relayed_challenge(base: &'static str, device: DeviceAuth, spki: &str) {
    refused_relayed_challenge_for(config(base, Some(device)), spki);
}

fn refused_relayed_challenge_for(config: Config, spki: &str) {
    let base = config.base_url.clone();
    let host = FakeHost::new(leak(base.clone()), spki);
    // The device holds a credential for HOST; this server relays HOST's challenge.
    host.challenge_host.set(HOST);
    let result = get_status(&Sessions::default(), &config, &host);
    assert!(matches!(result, Err(HttpError::Refused { status: 401, .. })), "{result:?}");
    assert_eq!(
        *host.exchanges.borrow(),
        vec![format!("POST {base}/api/auth/session/challenge")],
        "no signed POST /api/auth/session"
    );
    assert_eq!(host.headers(), vec![None], "the request goes without a session");
}

#[test]
fn a_relay_route_refuses_a_challenge_for_another_host() {
    let (device, spki) = enrolled_device();
    refused_relayed_challenge("https://connect.usetroupe.dev/v1/relay/host-x", device, &spki);
}

#[test]
fn a_config_built_for_another_host_refuses_its_challenge() {
    let (device, spki) = enrolled_device();
    refused_relayed_challenge_for(config_for(A, Some(device), "host-x"), &spki);
}

#[test]
fn a_relay_path_that_disagrees_with_the_expected_host_refuses() {
    let (device, spki) = enrolled_device();
    let relay = "https://connect.usetroupe.dev/v1/relay/host-1";
    refused_relayed_challenge_for(config_for(relay, Some(device), "host-x"), &spki);
}

#[test]
fn a_challenge_for_the_expected_host_signs_as_before() {
    let (device, spki) = enrolled_device();
    let relay = "https://connect.usetroupe.dev/v1/relay/host-1";
    for config in [config_for(A, Some(device.clone()), HOST), config_for(relay, Some(device.clone()), HOST), config(A, Some(device.clone()))] {
        let base = config.base_url.clone();
        let host = FakeHost::new(leak(base.clone()), &spki);
        assert_eq!(get_status(&Sessions::default(), &config, &host), Ok(json!({"branch": "dev"})));
        assert_eq!(host.exchange_count(), 2, "{base}: challenge and session");
        assert_eq!(host.headers(), vec![bearer("s1")], "{base}");
    }
}

/// Poll every future in turn until all are done (the browser's single-threaded runtime).
fn run_all<F: Future>(futures: Vec<F>) -> Vec<F::Output> {
    let mut futures: Vec<_> = futures.into_iter().map(Box::pin).collect();
    let mut out: Vec<Option<F::Output>> = futures.iter().map(|_| None).collect();
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    for _ in 0..1000 {
        for (future, slot) in futures.iter_mut().zip(out.iter_mut()) {
            if slot.is_none()
                && let std::task::Poll::Ready(value) = future.as_mut().poll(&mut cx)
            {
                *slot = Some(value);
            }
        }
        if out.iter().all(Option::is_some) {
            return out.into_iter().map(Option::unwrap).collect();
        }
    }
    panic!("the requests never finished");
}

#[test]
fn concurrent_requests_with_no_session_share_one_exchange() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    host.slow_posts.set(true);
    let sessions = Sessions::default();
    let config = config(A, Some(device));
    let requests: Vec<_> = (0..5)
        .map(|_| send(&sessions, &config, &host, |bearer| std::future::ready(host.route(bearer))))
        .collect();
    for result in run_all(requests) {
        assert_eq!(result, Ok(json!({"branch": "dev"})));
    }
    assert_eq!(host.exchange_count(), 2, "one challenge and one session for all five");
    assert_eq!(host.headers(), vec![bearer("s1"); 5], "every request carries the one session");
}

#[test]
fn requests_queued_behind_a_refused_exchange_take_its_refusal() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    host.slow_posts.set(true);
    *host.exchange_refusal.borrow_mut() = Some((401, "DEVICE_REVOKED"));
    let sessions = Sessions::default();
    let config = config(A, Some(device));
    let requests: Vec<_> = (0..5)
        .map(|_| send(&sessions, &config, &host, |bearer| std::future::ready(host.route(bearer))))
        .collect();
    for result in run_all(requests) {
        assert!(matches!(result, Err(HttpError::Refused { status: 401, ref code, .. }) if code == "DEVICE_REVOKED"), "{result:?}");
    }
    assert_eq!(host.exchange_count(), 2, "one challenge and one refused session POST for all five");
    assert!(host.headers().is_empty(), "no request is sent");
}

#[test]
fn a_host_clock_ahead_of_the_client_does_not_delay_the_refresh() {
    let (device, spki) = enrolled_device();
    let host = FakeHost::new(A, &spki);
    host.server_ahead.set(3_600_000);
    let sessions = Sessions::default();
    let config = config(A, Some(device));
    get_status(&sessions, &config, &host).unwrap();
    host.now.set(T0 + TTL - REFRESH_MARGIN_MS);
    get_status(&sessions, &config, &host).unwrap();
    assert_eq!(host.exchange_count(), 4, "refreshed at the client's issue time plus the host's TTL minus 30 s");
    assert_eq!(host.headers(), vec![bearer("s1"), bearer("s2")]);
}

#[test]
fn http_waits_for_enrollment_until_the_pinned_host_holds_a_credential() {
    let store = Arc::new(MemoryDeviceStore::new());
    let device = DeviceAuth::new(store.clone());
    let relay = "https://connect.example/v1/relay/host-1";
    let config = config(relay, Some(device));
    assert!(awaits_enrollment(&config), "no credential for host-1 yet: the first request waits");

    // `/ws` enrolls the device for host-1.
    let mut record = generate_device_key().unwrap();
    record.host_public_spki = Some("host-key".into());
    record.credential = Some("cred-1".into());
    record.device_id = Some("dev-1".into());
    let spki = record.public_spki.clone();
    store.install(HOST, record);
    assert!(!awaits_enrollment(&config));

    let host = FakeHost::new(relay, &spki);
    assert_eq!(get_status(&Sessions::default(), &config, &host).unwrap(), json!({"branch": "dev"}));
    assert_eq!(host.headers(), vec![bearer("s1")], "the first request carries a session, never no bearer");
}

#[test]
fn only_device_session_configs_wait_for_enrollment() {
    let (device, _) = enrolled_device();
    assert!(!awaits_enrollment(&config_for(A, Some(device.clone()), HOST)), "enrolled on the pinned host");
    assert!(awaits_enrollment(&config(A, Some(device.clone()))), "no pin: the host is not known before /ws");
    assert!(awaits_enrollment(&config_for(A, Some(device.clone()), "host-2")), "enrolled elsewhere only");
    let mut legacy = config(A, Some(device));
    legacy.token = Some("legacy".into());
    assert!(!awaits_enrollment(&legacy));
    assert!(!awaits_enrollment(&config(A, None)));
}

/// `host_pin_props_tests.rs`: every address, expected host and challenge.
#[test]
fn an_http_session_is_signed_for_only_with_the_host_the_config_is_for() {
    use crate::host_pin_props_tests::{A as FIRST, B as SECOND, cases};
    for case in cases() {
        let (device, spki) = enrolled_on(&[FIRST, SECOND]);
        let base = case.base_url();
        let host = FakeHost::new(leak(base.clone()), &spki);
        host.challenge_host.set(case.challenge);
        let config = Config { expected_host_id: case.expected.map(str::to_owned), ..config(&base, Some(device.clone())) };
        let _ = get_status(&Sessions::default(), &config, &host);
        // The host checks the signature of each session request.
        let signed = format!("POST {base}{SESSION_PATH}");
        assert_eq!(host.exchanges.borrow().contains(&signed), case.allowed(), "{case:?}: {:?}", host.exchanges.borrow());
        assert_eq!(host.headers()[0], case.allowed().then(|| bearer("s1")).flatten(), "{case:?}");
        assert!([FIRST, SECOND].iter().all(|id| device.has_stored_credential_for(id)), "{case:?}: a credential is gone");
    }
}
