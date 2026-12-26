//! Property for signed HTTP device sessions under concurrent requests (#3012, P1.3as), from
//! 18dee71d7 (#2921): HTTP to a device-authenticated host carries a short-lived session. That
//! change also fixed how sessions were first shared: two relay hosts behind one Connect origin
//! took each other's session, a client clock that was off moved the refresh, and a burst of
//! requests ran one exchange each.
//!
//! The test plays two hosts behind one relay origin, each with its own clock and session
//! lifetime. Requests to both run at once, and each case polls them in a random order. In
//! between, time passes, a host forgets its sessions, a host starts refusing the exchange or
//! loses the route, and requests are dropped halfway.
//!
//! The hosts judge when the client asks for a session and which one each request carries. They
//! do not check the exchange's body (host id, nonce, signature); the example tests do. The rules:
//! - a request carries its own host's current session, before its refresh time;
//! - a request goes without a session only while a failed exchange is backing off;
//! - an exchange starts only when none runs for that host, no back-off holds, and the current
//!   session is stale or was just refused to this request;
//! - a request that waited behind an exchange the host refused does not start its own;
//! - a request ends with the host's refusal only when that host refused an exchange after the
//!   request had asked for a session;
//! - a request is sent at most twice, the second time with another session, and it gives up
//!   after one 401 only when no new session could be had.
//!
//! A request is polled only when something woke it. At the end every request finishes, and once
//! the hosts work a new one succeeds.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, Wake, Waker};

use proptest::prelude::*;
use serde_json::{Value, json};

use super::{
    CHALLENGE_PATH, Exchange, LocalFlight, LocalFlights, SESSION_PATH, Sessions, send, session_base,
};
use crate::device::{DeviceKeyRecord, MemoryDeviceStore, generate_device_key};
use crate::http::HttpError;
use crate::{Config, DeviceAuth};

const HOSTS: [&str; 2] = ["host-1", "host-2"];
const T0: u64 = 10_000_000;
const HOUR: i64 = 3_600_000;
/// The rules' numbers, written out.
const CHALLENGE_LIFE: u64 = 30_000;
const BACKOFF: u64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Works,
    /// The session routes are missing: no session, and a back-off.
    Missing,
    /// The host refuses the device's sign-in for now.
    Refuses,
}

#[derive(Clone, Debug)]
enum Step {
    Send(usize),
    Poll(prop::sample::Index),
    Advance(u64),
    /// The host forgets every session it issued.
    Restart(usize),
    Mode(usize, Mode),
    /// A request is dropped halfway.
    Drop(prop::sample::Index),
}

fn step() -> impl Strategy<Value = Step> {
    let mode =
        prop_oneof![3 => Just(Mode::Works), 1 => Just(Mode::Missing), 1 => Just(Mode::Refuses)];
    prop_oneof![
        5 => (0..HOSTS.len()).prop_map(Step::Send),
        14 => any::<prop::sample::Index>().prop_map(Step::Poll),
        2 => prop_oneof![2 => 0u64..2_000, 2 => 25_000u64..70_000, 1 => 200_000u64..400_000].prop_map(Step::Advance),
        1 => (0..HOSTS.len()).prop_map(Step::Restart),
        1 => (0..HOSTS.len(), mode).prop_map(|(host, mode)| Step::Mode(host, mode)),
        1 => any::<prop::sample::Index>().prop_map(Step::Drop),
    ]
}

/// The session the client should be using.
#[derive(Clone, Debug)]
struct Current {
    bearer: String,
    refresh_at: u64,
}

struct HostState {
    /// How far this host's clock is from the client's.
    skew: i64,
    ttl: u64,
    mode: Mode,
    /// Sessions it accepts, with their expiry on its clock.
    live: Vec<(String, u64)>,
    current: Option<Current>,
    /// The request running an exchange, when it asked, and the host's time of the challenge.
    exchange: Option<(usize, u64, u64)>,
    backoff_until: u64,
    /// Requests waiting for the exchange, and those of them a refusal has answered.
    waiting: HashSet<usize>,
    answered: HashSet<usize>,
    /// When it last refused an exchange, until it issues a session.
    refused_at: Option<u64>,
}

#[derive(Default)]
struct Request {
    sent: Vec<Option<String>>,
    /// The session the host last refused to it.
    refused: Option<String>,
    /// When it last asked for a session.
    asked_at: Option<u64>,
}

struct Net {
    now: Cell<u64>,
    hosts: RefCell<[HostState; 2]>,
    requests: RefCell<HashMap<usize, Request>>,
    issued: Cell<u32>,
    /// The request whose exchange was answered with a session in the current poll.
    just_issued: Cell<Option<usize>>,
    flights: Rc<LocalFlights>,
    wrong: RefCell<Vec<String>>,
}

impl Net {
    fn expect(&self, ok: bool, what: impl FnOnce() -> String) {
        if !ok {
            self.wrong.borrow_mut().push(what());
        }
    }

    fn host_now(&self, host: &HostState) -> u64 {
        self.now
            .get()
            .checked_add_signed(host.skew)
            .expect("a host clock")
    }

    fn ask(&self, host: usize, id: usize) {
        let now = self.now.get();
        let hosts = &mut *self.hosts.borrow_mut();
        let h = &mut hosts[host];
        let refused = self
            .requests
            .borrow()
            .get(&id)
            .and_then(|r| r.refused.clone());
        self.expect(h.exchange.is_none(), || {
            format!("request {id} starts a second exchange with {host}")
        });
        self.expect(h.backoff_until <= now, || {
            format!("request {id} asks {host} during its back-off")
        });
        self.expect(!h.answered.contains(&id), || {
            format!("request {id} asks {host} again after its refusal")
        });
        if let Some(current) = &h.current {
            self.expect(
                now >= current.refresh_at || refused.as_ref() == Some(&current.bearer),
                || {
                    format!(
                        "request {id} replaces {host}'s fresh session {}",
                        current.bearer
                    )
                },
            );
        }
        h.current = None;
        h.exchange = Some((id, now, self.host_now(h)));
    }

    /// The host's answer to the exchange request `path` of request `id`.
    fn answer(&self, host: usize, id: usize, path: &str) -> (u16, Value) {
        let now = self.now.get();
        let hosts = &mut *self.hosts.borrow_mut();
        let h = &mut hosts[host];
        let clock = self.host_now(h);
        let (_, asked_at, _) = h.exchange.expect("an exchange");
        if h.mode == Mode::Missing {
            h.exchange = None;
            h.backoff_until = now + BACKOFF;
            return (404, json!("not found"));
        }
        if path == CHALLENGE_PATH {
            h.exchange = Some((id, asked_at, clock));
            return (
                200,
                json!({ "hostId": HOSTS[host], "nonce": format!("n{clock}"), "expiresAt": clock + CHALLENGE_LIFE }),
            );
        }
        let (_, _, challenged_at) = h.exchange.take().expect("an exchange");
        if h.mode == Mode::Refuses {
            h.answered.extend(h.waiting.iter().copied());
            h.refused_at = Some(now);
            return (
                401,
                json!({ "code": "DEVICE_PENDING", "error": "waiting for approval" }),
            );
        }
        self.issued.set(self.issued.get() + 1);
        let bearer = format!("{}-s{}", HOSTS[host], self.issued.get());
        let expires_at = clock + h.ttl;
        h.live.push((bearer.clone(), expires_at));
        // Its life on the host's clock, from when this client asked, less the margin.
        let life = expires_at - challenged_at;
        h.current = Some(Current {
            bearer: bearer.clone(),
            refresh_at: asked_at + life - (life / 5).min(30_000),
        });
        h.answered.clear();
        h.refused_at = None;
        self.just_issued.set(Some(id));
        (200, json!({ "session": bearer, "expiresAt": expires_at }))
    }

    /// Request `id` goes out with `bearer`.
    fn sent(&self, host: usize, id: usize, bearer: Option<&String>) {
        let now = self.now.get();
        let hosts = self.hosts.borrow();
        let h = &hosts[host];
        let mut requests = self.requests.borrow_mut();
        let request = requests.entry(id).or_default();
        match (bearer, &h.current) {
            (None, _) => {
                self.expect(request.sent.is_empty() && now < h.backoff_until, || {
                    format!("request {id} to {host} goes without a session")
                });
            }
            (Some(bearer), Some(current)) => {
                self.expect(*bearer == current.bearer, || {
                    format!(
                        "request {id} to {host} carries {bearer}, not {}",
                        current.bearer
                    )
                });
                self.expect(
                    now < current.refresh_at || self.just_issued.get() == Some(id),
                    || format!("request {id} to {host} carries the stale {bearer}"),
                );
            }
            (Some(bearer), None) => self.expect(false, || {
                format!("request {id} to {host} carries the dropped {bearer}")
            }),
        }
        self.expect(
            request.sent.len() < 2 && !request.sent.contains(&bearer.cloned()),
            || {
                format!(
                    "request {id} to {host} is sent again with {bearer:?} after {:?}",
                    request.sent
                )
            },
        );
        request.sent.push(bearer.cloned());
    }

    fn serve(&self, host: usize, id: usize, bearer: Option<String>) -> Result<(), HttpError> {
        let hosts = self.hosts.borrow();
        let clock = self.host_now(&hosts[host]);
        if bearer.as_ref().is_some_and(|b| {
            hosts[host]
                .live
                .iter()
                .any(|(s, expires)| s == b && clock < *expires)
        }) {
            return Ok(());
        }
        self.requests.borrow_mut().entry(id).or_default().refused = bearer;
        Err(HttpError::Refused {
            status: 401,
            code: "UNAUTHORIZED".into(),
            message: "Unauthorized".into(),
        })
    }

    fn finished(&self, host: usize, id: usize, result: &Result<(), HttpError>) {
        let Err(HttpError::Refused { code, .. }) = result else {
            return self.expect(result.is_ok(), || {
                format!("request {id} to {host} ended {result:?}")
            });
        };
        let sent = self
            .requests
            .borrow()
            .get(&id)
            .map_or(Vec::new(), |r| r.sent.clone());
        let backing_off = self.now.get() < self.hosts.borrow()[host].backoff_until;
        let asked_at = self.requests.borrow().get(&id).and_then(|r| r.asked_at);
        let refused = asked_at.is_some_and(|asked| {
            self.hosts.borrow()[host]
                .refused_at
                .is_some_and(|at| asked <= at)
        });
        let fair = match &sent[..] {
            sent if code == "DEVICE_PENDING" => sent.len() < 2 && refused,
            // Sent without a session: a 401 is its answer.
            [None] => true,
            [Some(_)] => backing_off,
            _ => sent.len() == 2,
        };
        self.expect(fair, || {
            format!("request {id} to {host} gave up with {code} after {sent:?}")
        });
    }

    fn forget(&self, host: usize, id: usize) {
        let h = &mut self.hosts.borrow_mut()[host];
        h.waiting.remove(&id);
        if h.exchange.is_some_and(|(by, ..)| by == id) {
            h.exchange = None;
        }
    }
}

/// Ready at the second poll, as a network reply is. The reply wakes the request.
fn trip() -> impl Future<Output = ()> {
    let mut sent = false;
    std::future::poll_fn(move |cx| {
        if std::mem::replace(&mut sent, true) {
            return Poll::Ready(());
        }
        cx.waker().wake_by_ref();
        Poll::Pending
    })
}

/// Whether a request was woken since its last poll.
struct Woken(AtomicBool);

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Wire {
    net: Rc<Net>,
    host: usize,
    id: usize,
}

impl Exchange for Wire {
    type Guard = LocalFlight;
    async fn guard(&self, key: &str) -> LocalFlight {
        self.net
            .requests
            .borrow_mut()
            .entry(self.id)
            .or_default()
            .asked_at = Some(self.net.now.get());
        self.net.hosts.borrow_mut()[self.host]
            .waiting
            .insert(self.id);
        let guard = self.net.flights.acquire(key).await;
        self.net.hosts.borrow_mut()[self.host]
            .waiting
            .remove(&self.id);
        guard
    }
    fn now_ms(&self) -> u64 {
        self.net.now.get()
    }
    async fn post(&self, path: &str, _: Option<String>) -> Result<(u16, Vec<u8>), String> {
        if path == CHALLENGE_PATH {
            self.net.ask(self.host, self.id);
        } else {
            assert_eq!(path, SESSION_PATH);
        }
        trip().await;
        let (status, body) = self.net.answer(self.host, self.id, path);
        Ok((status, body.to_string().into_bytes()))
    }
    async fn sign_external(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}

fn device() -> DeviceAuth {
    static KEY: OnceLock<DeviceKeyRecord> = OnceLock::new();
    let record = KEY.get_or_init(|| {
        let mut record = generate_device_key().expect("a device key");
        record.host_public_spki = Some("host-key".into());
        record.credential = Some("cred-1".into());
        record.device_id = Some("dev-1".into());
        record
    });
    let store = Arc::new(MemoryDeviceStore::new());
    for host in HOSTS {
        store.install(host, record.clone());
    }
    DeviceAuth::new(store)
}

struct Running<'a> {
    host: usize,
    id: usize,
    request: Pin<Box<dyn Future<Output = Result<(), HttpError>> + 'a>>,
    woken: Arc<Woken>,
}

fn start<'a>(
    net: &Rc<Net>,
    sessions: &'a Sessions,
    configs: &'a [Config; 2],
    host: usize,
    id: usize,
) -> Running<'a> {
    let net = Rc::clone(net);
    let request = async move {
        let wire = Wire {
            net: Rc::clone(&net),
            host,
            id,
        };
        send(sessions, &configs[host], &wire, |bearer| {
            net.sent(host, id, bearer.as_ref());
            let net = Rc::clone(&net);
            async move {
                trip().await;
                net.serve(host, id, bearer)
            }
        })
        .await
    };
    Running {
        host,
        id,
        request: Box::pin(request),
        woken: Arc::new(Woken(AtomicBool::new(true))),
    }
}

/// Poll request `at` once, and take it out when it finishes.
fn poll(net: &Net, running: &mut Vec<Running<'_>>, at: usize) -> Option<Result<(), HttpError>> {
    let Running {
        host,
        id,
        request,
        woken,
    } = &mut running[at];
    let (host, id) = (*host, *id);
    net.just_issued.set(None);
    woken.0.store(false, Ordering::Relaxed);
    let waker = Waker::from(Arc::clone(woken));
    let Poll::Ready(result) = request.as_mut().poll(&mut Context::from_waker(&waker)) else {
        return None;
    };
    net.finished(host, id, &result);
    drop(running.remove(at));
    Some(result)
}

fn right(net: &Net, at: &str) -> Result<(), TestCaseError> {
    let wrong = net.wrong.borrow();
    prop_assert!(wrong.is_empty(), "{}: {:?}", at, wrong);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn concurrent_requests_share_each_hosts_session_as_the_rules_say(
        skews in [-HOUR..HOUR, -HOUR..HOUR],
        ttls in [prop_oneof![Just(300_000u64), 20_000u64..200_000], prop_oneof![Just(300_000u64), 20_000u64..200_000]],
        steps in proptest::collection::vec(step(), 0..60),
    ) {
        let host = |i: usize| HostState {
            skew: skews[i],
            ttl: ttls[i],
            mode: Mode::Works,
            live: Vec::new(),
            current: None,
            exchange: None,
            backoff_until: 0,
            waiting: HashSet::new(),
            answered: HashSet::new(),
            refused_at: None,
        };
        let net = Rc::new(Net {
            now: Cell::new(T0),
            hosts: RefCell::new([host(0), host(1)]),
            requests: RefCell::default(),
            issued: Cell::new(0),
            just_issued: Cell::new(None),
            flights: Rc::default(),
            wrong: RefCell::default(),
        });
        let sessions = Sessions::default();
        let device = device();
        let configs = HOSTS.map(|host| Config {
            base_url: format!("https://connect.example/v1/relay/{host}"),
            token: None,
            device_id: "install".into(),
            client_instance_id: "win".into(),
            seed: 1,
            expected_host_id: None,
            host_local: None,
            device: Some(device.clone()),
        });
        prop_assert!(session_base(&configs[0].base_url).is_some());
        let mut running: Vec<Running<'_>> = Vec::new();
        let mut next = 0;
        for (i, step) in steps.iter().enumerate() {
            match step {
                Step::Send(host) => {
                    next += 1;
                    running.push(start(&net, &sessions, &configs, *host, next));
                }
                Step::Advance(ms) => net.now.set(net.now.get() + ms),
                Step::Restart(host) => net.hosts.borrow_mut()[*host].live.clear(),
                Step::Mode(host, mode) => net.hosts.borrow_mut()[*host].mode = *mode,
                Step::Poll(_) | Step::Drop(_) if running.is_empty() => {}
                Step::Poll(at) => {
                    let at = at.index(running.len());
                    // One nothing woke stays parked: polling it would hide a lost wake-up.
                    if running[at].woken.0.load(Ordering::Relaxed) {
                        poll(&net, &mut running, at);
                    }
                }
                Step::Drop(at) => {
                    let Running { host, id, request, .. } = running.remove(at.index(running.len()));
                    drop(request);
                    net.forget(host, id);
                }
            }
            right(&net, &format!("step {i} ({step:?})"))?;
        }

        // Everything still running finishes, polled only when something woke it.
        while !running.is_empty() {
            let woken = running.iter().position(|r| r.woken.0.load(Ordering::Relaxed));
            prop_assert!(woken.is_some(), "{} requests are never woken", running.len());
            poll(&net, &mut running, woken.expect("a woken request"));
            right(&net, "while finishing")?;
        }
        // Once the hosts work and the back-off is over, a new request succeeds.
        net.now.set(net.now.get() + BACKOFF);
        for (host, name) in HOSTS.iter().enumerate() {
            net.hosts.borrow_mut()[host].mode = Mode::Works;
            next += 1;
            running.push(start(&net, &sessions, &configs, host, next));
            let result = (0..20).find_map(|_| poll(&net, &mut running, 0));
            right(&net, "a new request")?;
            prop_assert_eq!(result, Some(Ok(())), "a new request to {}", name);
        }
    }
}
