use std::sync::Arc;

use client::http::{HttpError, HttpRequest, Method};
use client::link::Status;
use client::ws::Output;
use client::{CallId, Config, DeviceAuth};
use serde_json::{Value, json};

use super::*;
use crate::host::Fetch;
use crate::host_plaintext::PlaintextGate;
use crate::host_socket_http::SocketHttp;

/// A gated host that records what it sends and refuses.
#[derive(Default)]
struct FakeHost {
    gate: PlaintextGate,
    session_wait: crate::host_session_wait::SessionWait,
    socket: SocketHttp,
    calls: Vec<(CallId, Value)>,
    refused: Vec<(Fetch, HttpError)>,
    media_refused: Vec<(String, HttpError)>,
}

impl GatedHost for FakeHost {
    fn gate(&mut self) -> &mut PlaintextGate {
        &mut self.gate
    }
    fn session_wait(&mut self) -> &mut crate::host_session_wait::SessionWait {
        &mut self.session_wait
    }
    fn send_request(&mut self, _: HttpRequest, _: Fetch) {
        panic!("the backstop never resends over HTTP");
    }
    fn send_stream(&mut self, _: HttpRequest, _: Fetch) {
        panic!("the backstop never resends over HTTP");
    }
    fn send_media(&mut self, _: String) {
        panic!("the backstop never resends over HTTP");
    }
    fn send_web_image(&mut self, _: String) {
        panic!("the backstop never resends over HTTP");
    }
    fn push_refused(&mut self, tag: Fetch, refusal: HttpError) {
        self.refused.push((tag, refusal));
    }
    fn push_media_refused(&mut self, path: String, refusal: HttpError) {
        self.media_refused.push((path, refusal));
    }
    fn socket_http(&mut self) -> Option<&mut SocketHttp> {
        Some(&mut self.socket)
    }
    fn send_socket_call(&mut self, call: CallId, payload: Value) {
        self.calls.push((call, payload));
    }
}

fn config(token: Option<&str>, device: bool) -> Config {
    Config {
        base_url: "https://host.example".into(),
        token: token.map(str::to_owned),
        device_id: "install".into(),
        client_instance_id: "win".into(),
        seed: 1,
        expected_host_id: None,
        host_local: None,
        device: device.then(|| DeviceAuth::new(Arc::new(client::device::MemoryDeviceStore::new()))),
    }
}

fn refused(status: u16, code: &str) -> Result<Value, HttpError> {
    Err(HttpError::Refused { status, code: code.into(), message: code.into() })
}

fn git_status() -> HttpRequest {
    HttpRequest {
        method: Method::Post,
        path: "/git/status".into(),
        body: Some(json!({"cwd": "/w"})),
        command_id: None,
    }
}

#[test]
fn only_a_device_session_401_goes_to_the_backstop() {
    let device = config(None, true);
    assert!(needs_backstop(&device, &refused(401, "UNAUTHORIZED")));
    assert!(needs_backstop(&device, &refused(401, "AUTH_EXPIRED")));
    for code in ["DEVICE_REVOKED", "DEVICE_PENDING", "DEVICE_REJECTED", "AUTH_REVOKED"] {
        assert!(!needs_backstop(&device, &refused(401, code)), "{code} keeps its handling");
    }
    assert!(!needs_backstop(&device, &refused(403, "READ_ONLY")));
    assert!(!needs_backstop(&device, &Ok(Value::Null)));
    assert!(!needs_backstop(&config(Some("legacy"), true), &refused(401, "UNAUTHORIZED")));
    assert!(!needs_backstop(&config(None, false), &refused(401, "UNAUTHORIZED")));
}

#[test]
fn route_hands_a_refused_request_back_with_its_refusal() {
    let (mut backstop, mut delivered) = (Vec::new(), Vec::new());
    let tag = Fetch::FolderEmpty("/w".into());
    route(
        &config(None, true),
        refused(401, "UNAUTHORIZED"),
        || Held::Request(git_status(), tag.clone()),
        |r| backstop.push(r),
        |result| delivered.push(result),
    );
    assert!(delivered.is_empty());
    assert!(matches!(&backstop[..], [(Held::Request(request, _), HttpError::Refused { status: 401, .. })] if request.path == "/git/status"));

    route(&config(None, true), Ok(json!(1)), || unreachable!(), |_| unreachable!(), |result| delivered.push(result));
    assert_eq!(delivered, vec![Ok(json!(1))]);
}

#[test]
fn a_refused_request_goes_over_the_live_link() {
    let mut host = FakeHost::default();
    let tag = Fetch::FolderEmpty("/w".into());
    let request = git_status();
    let backstop = (Held::Request(request, tag), refused(401, "UNAUTHORIZED").unwrap_err());
    resend(&mut host, true, vec![backstop]);
    assert!(host.refused.is_empty());
    assert_eq!(host.calls.len(), 1);
    let payload = &host.calls[0].1;
    assert_eq!(payload["method"], "POST");
    assert_eq!(payload["path"], "/git/status");
}

#[test]
fn without_a_live_link_the_refusal_is_reported() {
    let mut host = FakeHost::default();
    let tag = Fetch::FolderEmpty("/w".into());
    resend(
        &mut host,
        false,
        vec![
            (Held::Request(git_status(), tag), refused(401, "UNAUTHORIZED").unwrap_err()),
            (Held::Media("/w/a.png".into()), refused(401, "UNAUTHORIZED").unwrap_err()),
        ],
    );
    assert!(host.calls.is_empty());
    assert!(matches!(&host.refused[..], [(Fetch::FolderEmpty(_), HttpError::Refused { status: 401, .. })]));
    assert_eq!(host.media_refused.len(), 1);
}

#[test]
fn the_link_is_live_only_while_its_status_says_so() {
    let mut live = false;
    track_link(&mut live, &[Output::Status(Status::Connecting), Output::Status(Status::Live)]);
    assert!(live);
    track_link(&mut live, &[]);
    assert!(live);
    track_link(&mut live, &[Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 })]);
    assert!(!live);
}
