use std::sync::Arc;

use client::device::{MemoryDeviceStore, generate_device_key};
use client::http::{HttpError, HttpRequest};
use client::link::Status;
use client::ws::Output;
use client::{CallId, Config, DeviceAuth};
use serde_json::Value;

use super::*;
use crate::host::Fetch;
use crate::host_plaintext::{GatedHost, PlaintextGate, admit};
use crate::host_socket_http::SocketHttp;

/// A gated host that records the paths it sends over HTTP.
#[derive(Default)]
struct FakeHost {
    gate: PlaintextGate,
    session_wait: SessionWait,
    socket: SocketHttp,
    http: Vec<String>,
}

impl GatedHost for FakeHost {
    fn gate(&mut self) -> &mut PlaintextGate {
        &mut self.gate
    }
    fn session_wait(&mut self) -> &mut SessionWait {
        &mut self.session_wait
    }
    fn send_request(&mut self, request: HttpRequest, _: Fetch) {
        self.http.push(request.path);
    }
    fn send_stream(&mut self, request: HttpRequest, _: Fetch) {
        self.http.push(request.path);
    }
    fn send_media(&mut self, path: String) {
        self.http.push(path);
    }
    fn send_web_image(&mut self, url: String) {
        self.http.push(url);
    }
    fn push_refused(&mut self, _: Fetch, refusal: HttpError) {
        panic!("nothing is refused here: {refusal}");
    }
    fn push_media_refused(&mut self, _: String, refusal: HttpError) {
        panic!("nothing is refused here: {refusal}");
    }
    fn socket_http(&mut self) -> Option<&mut SocketHttp> {
        Some(&mut self.socket)
    }
    fn send_socket_call(&mut self, _: CallId, _: Value) {
        panic!("nothing goes over the /ws link here");
    }
}

const RELAY: &str = "https://connect.example/v1/relay/host-1";

fn config(store: Arc<MemoryDeviceStore>, token: Option<&str>) -> Config {
    Config {
        base_url: RELAY.into(),
        token: token.map(str::to_owned),
        device_id: "install".into(),
        client_instance_id: "win".into(),
        seed: 1,
        expected_host_id: None,
        host_local: None,
        device: Some(DeviceAuth::new(store)),
    }
}

fn enroll(store: &MemoryDeviceStore) {
    let mut record = generate_device_key().unwrap();
    record.host_public_spki = Some("host-key".into());
    record.credential = Some("cred-1".into());
    record.device_id = Some("dev-1".into());
    store.install("host-1", record);
}

fn host_for(config: &Config) -> FakeHost {
    FakeHost {
        session_wait: SessionWait::for_link(config, false),
        ..FakeHost::default()
    }
}

/// Follows the link and sends what it released.
fn follow(host: &mut FakeHost, outputs: &[Output], now: f64) {
    for held in host.session_wait.follow(outputs, now) {
        admit(host, held);
    }
}

fn open_panels(host: &mut FakeHost) {
    for path in ["/server/config", "/shells", "/worktree/list"] {
        admit(
            host,
            Held::Request(HttpRequest::get(path), Fetch::FolderEmpty(path.into())),
        );
    }
}

fn status(status: Status) -> Vec<Output> {
    vec![Output::Status(status)]
}

#[test]
fn the_first_requests_wait_for_the_ws_sign_in_then_go() {
    let store = Arc::new(MemoryDeviceStore::new());
    let config = config(store.clone(), None);
    let mut host = host_for(&config);

    open_panels(&mut host);
    follow(&mut host, &status(Status::Connecting), 0.0);
    assert!(
        host.http.is_empty(),
        "nothing leaves before /ws enrolls the device"
    );

    enroll(&store);
    follow(&mut host, &status(Status::Live), 0.5);
    assert_eq!(
        host.http,
        vec!["/server/config", "/shells", "/worktree/list"]
    );

    admit(
        &mut host,
        Held::Request(HttpRequest::get("/git/log"), Fetch::FolderEmpty("g".into())),
    );
    assert_eq!(
        host.http.last().map(String::as_str),
        Some("/git/log"),
        "later requests go at once"
    );
}

#[test]
fn a_retrying_link_keeps_them_waiting_and_a_halted_one_lets_them_go() {
    let config = config(Arc::new(MemoryDeviceStore::new()), None);
    let mut host = host_for(&config);
    open_panels(&mut host);
    follow(
        &mut host,
        &status(Status::Reconnecting {
            tries: 1,
            delay_s: 1.0,
        }),
        0.0,
    );
    assert!(host.http.is_empty());
    follow(
        &mut host,
        &status(Status::Halted {
            code: "DEVICE_PENDING".into(),
            message: "pending".into(),
        }),
        1.0,
    );
    assert_eq!(
        host.http.len(),
        3,
        "a link that stopped trying does not strand them"
    );
}

#[test]
fn an_enrolled_device_or_a_token_config_sends_at_once() {
    let store = Arc::new(MemoryDeviceStore::new());
    enroll(&store);
    let mut enrolled = host_for(&config(store, None));
    open_panels(&mut enrolled);
    assert_eq!(enrolled.http.len(), 3);

    let mut legacy = host_for(&config(Arc::new(MemoryDeviceStore::new()), Some("token")));
    open_panels(&mut legacy);
    assert_eq!(legacy.http.len(), 3);
}

#[test]
fn the_bare_health_probe_never_waits() {
    let config = config(Arc::new(MemoryDeviceStore::new()), None);
    let mut host = host_for(&config);
    admit(
        &mut host,
        Held::Request(HttpRequest::get("/health"), Fetch::HostHealth),
    );
    assert_eq!(host.http, vec!["/health"]);
}

#[test]
fn a_link_that_keeps_reconnecting_lets_them_go_after_ten_seconds() {
    let config = config(Arc::new(MemoryDeviceStore::new()), None);
    let mut host = host_for(&config);
    open_panels(&mut host);
    let reconnecting = |tries| {
        status(Status::Reconnecting {
            tries,
            delay_s: 2.0,
        })
    };

    follow(&mut host, &reconnecting(1), 100.0);
    assert_eq!(host.session_wait.due(104.0), Some(110.0));
    follow(&mut host, &reconnecting(2), 105.0);
    follow(&mut host, &[], 109.9);
    assert!(host.http.is_empty(), "still inside the 10 s hold");

    follow(&mut host, &reconnecting(3), 110.0);
    assert_eq!(
        host.http,
        vec!["/server/config", "/shells", "/worktree/list"]
    );
    assert_eq!(host.session_wait.due(111.0), None);

    admit(
        &mut host,
        Held::Request(HttpRequest::get("/git/log"), Fetch::FolderEmpty("g".into())),
    );
    assert_eq!(
        host.http.last().map(String::as_str),
        Some("/git/log"),
        "no second hold"
    );
}

#[test]
fn the_hold_clock_starts_when_the_app_asks_when_to_wake() {
    let config = config(Arc::new(MemoryDeviceStore::new()), None);
    let mut host = host_for(&config);
    assert_eq!(host.session_wait.due(1.0), None, "nothing held, no wake");
    open_panels(&mut host);
    assert_eq!(host.session_wait.due(5.0), Some(15.0));
    follow(&mut host, &[], 15.0);
    assert_eq!(host.http.len(), 3);
}
