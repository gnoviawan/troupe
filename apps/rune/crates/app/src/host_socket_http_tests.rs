use client::http::{HttpError, HttpRequest, Method};
use client::ws::Output;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::*;
use crate::host_plaintext::{PlaintextGate, PlaintextHttp, admit};

/// A gated host that records what it would send.
#[derive(Default)]
struct FakeHost {
    gate: PlaintextGate,
    session_wait: crate::host_session_wait::SessionWait,
    socket: SocketHttp,
    live: bool,
    http: Vec<String>,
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
    fn send_request(&mut self, request: HttpRequest, _tag: Fetch) {
        self.http.push(request.path);
    }
    fn send_stream(&mut self, request: HttpRequest, _tag: Fetch) {
        self.http.push(request.path);
    }
    fn send_media(&mut self, path: String) {
        self.http.push(path);
    }
    fn send_web_image(&mut self, url: String) {
        self.http.push(url);
    }
    fn push_refused(&mut self, tag: Fetch, refusal: HttpError) {
        self.refused.push((tag, refusal));
    }
    fn push_media_refused(&mut self, path: String, refusal: HttpError) {
        self.media_refused.push((path, refusal));
    }
    fn socket_http(&mut self) -> Option<&mut SocketHttp> {
        if self.live { Some(&mut self.socket) } else { None }
    }
    fn send_socket_call(&mut self, call: CallId, payload: Value) {
        self.calls.push((call, payload));
    }
}

fn e2ee_only_host() -> FakeHost {
    let mut host = FakeHost { live: true, ..FakeHost::default() };
    host.gate.set(PlaintextHttp::Refused);
    host
}

fn tag(path: &str) -> Fetch {
    Fetch::FolderEmpty(path.into())
}

fn reply(status: u16, content_type: &str, body: &[u8]) -> Result<Option<Value>, WsError> {
    Ok(Some(json!({
        "status": status,
        "headers": { "content-type": content_type },
        "bodyB64": B64.encode(body),
    })))
}

fn ws_error(code: &str) -> Result<Option<Value>, WsError> {
    Err(WsError { code: code.into(), message: format!("{code} message"), details: None })
}

fn code_of(result: &Result<Value, HttpError>) -> Option<&str> {
    match result {
        Err(HttpError::Refused { code, .. }) => Some(code),
        _ => None,
    }
}

#[test]
fn an_e2ee_only_relay_reads_a_file_over_the_socket_and_sends_no_plaintext() {
    let mut host = e2ee_only_host();
    admit(&mut host, Held::Request(HttpRequest::get("/fs/read?path=%2Fp%2Fa.txt"), tag("a")));
    assert!(host.http.is_empty(), "nothing goes to the relay in plaintext");
    assert!(host.refused.is_empty(), "the read is not refused");
    let (call, payload) = host.calls.pop().expect("one http.invoke call");
    assert_eq!(payload["method"], "GET");
    assert_eq!(payload["path"], "/fs/read?path=%2Fp%2Fa.txt");
    assert!(call > SOCKET_CALLS);

    let unrelated = Output::Reply { call: 7, result: Ok(None) };
    let body = br#"{"success":true,"data":"contents"}"#;
    let (rest, replies) = host
        .socket
        .intercept(vec![unrelated.clone(), Output::Reply { call, result: reply(200, "application/json", body) }]);
    assert_eq!(rest, vec![unrelated], "the app keeps its own replies");
    assert_eq!(replies.fetched, vec![(tag("a"), Ok(json!("contents")))]);
    let (_, again) = host.socket.intercept(vec![Output::Reply { call, result: Ok(None) }]);
    assert!(again.fetched.is_empty(), "a call is answered once");
}

#[test]
fn a_write_carries_its_body_and_command_id() {
    let request = HttpRequest {
        method: Method::Post,
        path: "/fs/write".into(),
        body: Some(json!({ "path": "/p/a.txt", "content": "hi" })),
        command_id: Some("cmd-1".into()),
    };
    let payload = request_payload(&request).expect("a workspace route");
    assert_eq!(payload["method"], "POST");
    assert_eq!(payload["headers"]["x-command-id"], "cmd-1");
    assert_eq!(payload["headers"]["content-type"], "application/json");
    let body = B64.decode(payload["bodyB64"].as_str().unwrap()).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!({ "path": "/p/a.txt", "content": "hi" }));
    assert!(payload["headers"].get("authorization").is_none());
}

#[test]
fn a_route_the_computer_does_not_carry_keeps_the_e2ee_only_refusal() {
    let mut host = e2ee_only_host();
    admit(&mut host, Held::Request(HttpRequest::get("/connect/status"), tag("status")));
    admit(&mut host, Held::WebImage("https://example.com/a.png".into()));
    assert!(host.calls.is_empty());
    assert!(host.http.is_empty());
    assert_eq!(host.refused.len(), 1);
    assert!(matches!(&host.refused[0].1, HttpError::Refused { code, .. } if code == "E2EE_ONLY"));
    assert_eq!(host.media_refused.len(), 1);
}

#[test]
fn without_a_live_link_the_request_is_refused_as_before() {
    let mut host = e2ee_only_host();
    host.live = false;
    admit(&mut host, Held::Request(HttpRequest::get("/git/status"), tag("git")));
    assert!(host.calls.is_empty());
    assert_eq!(host.refused.len(), 1);
}

#[test]
fn a_streamed_worktree_create_arrives_whole_with_its_frames_first() {
    let mut host = e2ee_only_host();
    let request = HttpRequest {
        method: Method::Post,
        path: "/worktree/create".into(),
        body: Some(json!({ "projectPath": "/p" })),
        command_id: Some("wt-1".into()),
    };
    admit(&mut host, Held::Stream(request, tag("wt")));
    let (call, _) = host.calls.pop().expect("one call");
    let ndjson = b"{\"type\":\"preparing\"}\n{\"type\":\"progress\",\"line\":\"a\"}\n{\"type\":\"result\",\"result\":{\"success\":true,\"data\":{\"path\":\"/w\"}}}\n";
    let (_, replies) = host
        .socket
        .intercept(vec![Output::Reply { call, result: reply(200, "application/x-ndjson", ndjson) }]);
    assert_eq!(replies.streamed.len(), 2);
    assert_eq!(replies.streamed[1].1["line"], "a");
    assert_eq!(replies.fetched, vec![(tag("wt"), Ok(json!({ "path": "/w" })))]);
}

#[test]
fn media_reads_return_bytes_or_the_routes_refusal() {
    let mut host = e2ee_only_host();
    admit(&mut host, Held::Media("/p/a.png".into()));
    admit(&mut host, Held::Media("/p/b.png".into()));
    let (second, payload) = host.calls.pop().unwrap();
    let (first, _) = host.calls.pop().unwrap();
    assert!(payload["path"].as_str().unwrap().starts_with("/fs/raw?path="));
    let refused = br#"{"success":false,"code":"NOT_FOUND","error":"missing"}"#;
    let (_, replies) = host.socket.intercept(vec![
        Output::Reply { call: first, result: reply(200, "image/png", b"\x89PNG") },
        Output::Reply { call: second, result: reply(404, "application/json", refused) },
    ]);
    assert_eq!(replies.media[0], ("/p/a.png".to_owned(), Ok(b"\x89PNG".to_vec())));
    assert!(matches!(&replies.media[1].1, Err(HttpError::Refused { status: 404, code, .. }) if code == "NOT_FOUND"));
}

#[test]
fn route_status_and_socket_failures_read_like_http() {
    let mut host = e2ee_only_host();
    for path in ["/fs/read?path=a", "/fs/read?path=b", "/fs/read?path=c", "/fs/read?path=d"] {
        admit(&mut host, Held::Request(HttpRequest::get(path), tag(path)));
    }
    let calls: Vec<CallId> = host.calls.iter().map(|(call, _)| *call).collect();
    let read_only = br#"{"success":false,"code":"READ_ONLY","error":"Read only"}"#;
    let (_, replies) = host.socket.intercept(vec![
        Output::Reply { call: calls[0], result: reply(403, "application/json", read_only) },
        Output::Reply { call: calls[1], result: ws_error("HTTP_INVOKE_ROUTE_REFUSED") },
        Output::Reply { call: calls[2], result: ws_error("closed") },
        Output::Reply { call: calls[3], result: ws_error("HTTP_INVOKE_TOO_LARGE") },
    ]);
    let results: Vec<&Result<Value, HttpError>> = replies.fetched.iter().map(|(_, r)| r).collect();
    assert_eq!(code_of(results[0]), Some("READ_ONLY"));
    assert_eq!(code_of(results[1]), Some("E2EE_ONLY"));
    assert!(matches!(results[2], Err(HttpError::Network(_))), "a lost link is retried, not refused");
    assert!(matches!(results[3], Err(HttpError::Refused { status: 413, .. })));
}

#[test]
fn a_large_media_read_asks_for_one_window_per_call() {
    let mut host = e2ee_only_host();
    admit(&mut host, Held::Media("/p/clip.mp4".into()));
    let (first, payload) = host.calls.pop().expect("the first window's call");
    assert_eq!(payload["path"], "/fs/raw?path=%2Fp%2Fclip.mp4&offset=0&length=2097152");
    let window = vec![1u8; 2 * 1024 * 1024];
    let (_, replies) =
        host.socket.intercept(vec![Output::Reply { call: first, result: reply(206, "video/mp4", &window) }]);
    assert!(replies.media.is_empty(), "a full window does not end the read");
    let [(second, payload)] = replies.calls.as_slice() else {
        panic!("one call for the next window, got {:?}", replies.calls.len());
    };
    assert_eq!(payload["method"], "GET");
    assert_eq!(payload["path"], "/fs/raw?path=%2Fp%2Fclip.mp4&offset=2097152&length=2097152");
    let (_, replies) =
        host.socket.intercept(vec![Output::Reply { call: *second, result: reply(206, "video/mp4", b"end") }]);
    assert!(replies.calls.is_empty());
    assert_eq!(replies.media, vec![("/p/clip.mp4".to_owned(), Ok([window, b"end".to_vec()].concat()))]);
}

#[test]
fn a_socket_media_read_ends_on_416_and_fails_with_a_failed_window() {
    let mut host = e2ee_only_host();
    admit(&mut host, Held::Media("/p/a.mp4".into()));
    admit(&mut host, Held::Media("/p/b.mp4".into()));
    let first: Vec<CallId> = host.calls.iter().map(|(call, _)| *call).collect();
    let window = vec![1u8; 2 * 1024 * 1024];
    let (_, replies) = host.socket.intercept(vec![
        Output::Reply { call: first[0], result: reply(206, "video/mp4", &window) },
        Output::Reply { call: first[1], result: reply(206, "video/mp4", &window) },
    ]);
    let next: Vec<CallId> = replies.calls.iter().map(|(call, _)| *call).collect();
    let (_, replies) = host.socket.intercept(vec![
        Output::Reply { call: next[0], result: reply(416, "text/plain", b"") },
        Output::Reply { call: next[1], result: ws_error("HTTP_INVOKE_TOO_LARGE") },
    ]);
    assert_eq!(replies.media[0], ("/p/a.mp4".to_owned(), Ok(window)));
    assert_eq!(
        replies.media[1],
        (
            "/p/b.mp4".to_owned(),
            Err(HttpError::Refused {
                status: 413,
                code: "HTTP_INVOKE_TOO_LARGE".into(),
                message: "HTTP_INVOKE_TOO_LARGE message".into(),
            })
        )
    );
}
