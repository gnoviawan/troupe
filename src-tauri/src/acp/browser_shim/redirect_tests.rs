//! The one same-origin redirect `deliver_auth_redirect` follows. Codex answers
//! its callback with a 302 to `/success` and finishes the login only once
//! `/success` is requested.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::*;

/// A loopback listener that answers each request with the next response and
/// records the request lines.
struct Listener {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    fn start(responses: impl FnOnce(u16) -> Vec<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let responses = responses(port);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (record, stopped) = (seen.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut responses = responses.into_iter();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                record.lock().unwrap().push(line.trim_end().to_string());
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                        break;
                    }
                }
                let Some(response) = responses.next() else {
                    return;
                };
                let _ = stream.write_all(response.as_bytes());
            }
        });
        Self {
            port,
            seen,
            stop,
            thread: Some(thread),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn found(location: &str) -> String {
    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

fn ok() -> String {
    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
}

#[tokio::test]
async fn a_redirect_to_the_same_loopback_origin_is_followed() {
    let listener = Listener::start(|port| {
        vec![
            found(&format!("http://127.0.0.1:{port}/success?id_token=t")),
            ok(),
        ]
    });
    let status = deliver_auth_redirect(&listener.url("/auth/callback?code=c")).await;
    assert_eq!(status, Ok(200));
    assert_eq!(
        listener.seen(),
        [
            "GET /auth/callback?code=c HTTP/1.1",
            "GET /success?id_token=t HTTP/1.1"
        ]
    );
}

#[tokio::test]
async fn a_relative_redirect_is_resolved_against_the_callback() {
    let listener = Listener::start(|_| vec![found("/success"), ok()]);
    let status = deliver_auth_redirect(&listener.url("/auth/callback")).await;
    assert_eq!(status, Ok(200));
    assert_eq!(listener.seen()[1], "GET /success HTTP/1.1");
}

#[tokio::test]
async fn only_one_redirect_is_followed() {
    let listener = Listener::start(|_| vec![found("/one"), found("/two"), ok()]);
    let status = deliver_auth_redirect(&listener.url("/cb")).await;
    assert_eq!(status, Ok(302));
    assert_eq!(listener.seen().len(), 2);
}

#[tokio::test]
async fn a_redirect_to_another_origin_is_not_followed() {
    let other = Listener::start(|_| vec![ok()]);
    let other_port = other.port;
    type Target = fn(u16, u16) -> String;
    let targets: [Target; 6] = [
        |_, other| format!("http://127.0.0.1:{other}/success"),
        |port, _| format!("https://127.0.0.1:{port}/success"),
        |port, _| format!("http://localhost:{port}/success"),
        |port, _| format!("http://127.0.0.2:{port}/success"),
        |_, _| "https://chatgpt.com/codex/open-app?source=login".to_string(),
        |_, _| "file:///etc/passwd".to_string(),
    ];
    for target in targets {
        let listener = Listener::start(|port| vec![found(&target(port, other_port)), ok()]);
        let status = deliver_auth_redirect(&listener.url("/cb")).await;
        assert_eq!(status, Ok(302), "{}", target(listener.port, other_port));
        assert_eq!(listener.seen().len(), 1);
    }
    assert!(other.seen().is_empty(), "another port got a request");
}

#[tokio::test]
async fn a_failed_follow_up_does_not_repeat_the_url() {
    let listener = Listener::start(|_| vec![found("/success?id_token=secret-token")]);
    let error = deliver_auth_redirect(&listener.url("/cb?code=secret-code"))
        .await
        .expect_err("the listener dropped the second request");
    assert!(
        error.contains(&format!("127.0.0.1:{}", listener.port)),
        "{error}"
    );
    assert!(!error.contains("secret"), "{error}");
}
