use std::io::{Read, Write};
use std::path::Path;

use super::*;

fn ask_with(input: &str, state_dir: &Path) -> (PrivacyAnswers, String) {
    let mut stdin = std::io::BufReader::new(input.as_bytes());
    let mut stdout = Vec::new();
    let answers = ask(&mut stdin, &mut stdout, state_dir);
    (answers, String::from_utf8(stdout).unwrap())
}

fn state_file(state_dir: &Path) -> serde_json::Value {
    let path = state_dir.join("telemetry").join("state.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn stub_server(reply: &'static str) -> (u16, std::thread::JoinHandle<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = stream.read(&mut buf).unwrap();
            request.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&request).to_string();
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text[..end]
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|value| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    break;
                }
            }
            if n == 0 {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .unwrap();
        String::from_utf8(request).unwrap()
    });
    (port, handle)
}

fn announce_running_server(state_dir: &Path, port: u16, token: &str) {
    crate::server_devices::write_control_discovery(state_dir, port).unwrap();
    crate::web::auth::persist_owner_only_file(
        &state_dir.join(crate::web::auth::WEB_AUTH_TOKEN_FILE),
        &format!("{token}\n"),
    )
    .unwrap();
}

#[test]
fn a_first_run_defaults_to_usage_yes_and_errors_no() {
    let state_dir = tempfile::tempdir().unwrap();
    let (answers, shown) = ask_with("\n\n", state_dir.path());
    assert_eq!(
        answers,
        PrivacyAnswers {
            usage: true,
            errors: false
        }
    );
    assert!(
        shown.contains(&format!("{USAGE_QUESTION} [Y/n]: ")),
        "got: {shown}"
    );
    assert!(
        shown.contains(&format!("{ERRORS_QUESTION} [y/N]: ")),
        "got: {shown}"
    );
    assert!(shown.contains(NEVER_IN_PING_OR_USAGE), "got: {shown}");
    assert!(shown.contains(ERROR_REPORTS), "got: {shown}");
    assert!(
        !state_dir.path().join("telemetry").exists(),
        "asking writes nothing"
    );
}

#[test]
fn typed_answers_replace_the_defaults() {
    let state_dir = tempfile::tempdir().unwrap();
    let (answers, _) = ask_with("n\ny\n", state_dir.path());
    assert_eq!(
        answers,
        PrivacyAnswers {
            usage: false,
            errors: true
        }
    );
}

#[test]
fn a_rerun_keeps_what_the_host_already_chose() {
    let state_dir = tempfile::tempdir().unwrap();
    state::save_answers(state_dir.path(), false, true).unwrap();
    let (answers, shown) = ask_with("\n\n", state_dir.path());
    assert_eq!(
        answers,
        PrivacyAnswers {
            usage: false,
            errors: true
        }
    );
    assert!(
        shown.contains(&format!("{USAGE_QUESTION} [y/N]: ")),
        "got: {shown}"
    );
    assert!(
        shown.contains(&format!("{ERRORS_QUESTION} [Y/n]: ")),
        "got: {shown}"
    );
}

#[test]
fn a_host_that_never_showed_the_notice_gets_the_first_run_defaults() {
    let state_dir = tempfile::tempdir().unwrap();
    let dir = state::telemetry_dir(state_dir.path());
    let mut unnoticed = TelemetryState::fresh();
    unnoticed.errors = Choice::Granted;
    state::save(&dir, &unnoticed).unwrap();
    let (answers, _) = ask_with("\n\n", state_dir.path());
    assert_eq!(answers, PrivacyAnswers::DEFAULT);
}

#[test]
fn with_no_server_running_the_answers_go_to_the_state_file_only() {
    let state_dir = tempfile::tempdir().unwrap();
    let mut stdout = Vec::new();
    save_via_server_or_file(
        &mut stdout,
        PrivacyAnswers {
            usage: false,
            errors: false,
        },
        state_dir.path(),
    );
    let state = state_file(state_dir.path());
    assert_eq!(state["usage"], "denied");
    assert_eq!(state["errors"], "denied");
    assert!(state["noticed_at_ms"].as_i64().is_some());
    assert!(!crate::web::server_config_file::server_config_path(state_dir.path()).exists());
    let shown = String::from_utf8(stdout).unwrap();
    assert!(shown.contains("TROUPE_TELEMETRY=off"), "got: {shown}");
}

#[test]
fn a_running_server_takes_the_answers_through_its_api() {
    let state_dir = tempfile::tempdir().unwrap();
    let (port, server) = stub_server(r#"{"success":true,"data":null}"#);
    announce_running_server(state_dir.path(), port, "tok-privacy");
    let mut stdout = Vec::new();
    save_via_server_or_file(
        &mut stdout,
        PrivacyAnswers {
            usage: false,
            errors: true,
        },
        state_dir.path(),
    );
    let request = server.join().unwrap();
    let lower = request.to_ascii_lowercase();
    assert!(
        lower.starts_with("put /api/telemetry http/1.1"),
        "got: {request}"
    );
    assert!(
        lower.contains("authorization: bearer tok-privacy"),
        "got: {request}"
    );
    let body: serde_json::Value =
        serde_json::from_str(&request[request.find("\r\n\r\n").unwrap() + 4..]).unwrap();
    assert_eq!(
        body,
        serde_json::json!({ "noticed": true, "usage": "denied", "errors": "granted" })
    );
    assert!(
        !state_dir.path().join("telemetry").exists(),
        "the server owns state.json"
    );
    let shown = String::from_utf8(stdout).unwrap();
    assert!(
        shown.contains(&format!("running server on port {port}")),
        "got: {shown}"
    );
}

#[test]
fn a_server_that_refuses_leaves_the_answers_in_the_state_file() {
    let state_dir = tempfile::tempdir().unwrap();
    let (port, server) = stub_server(r#"{"success":false,"error":"no","code":"FORBIDDEN"}"#);
    announce_running_server(state_dir.path(), port, "tok-privacy");
    let mut stdout = Vec::new();
    save_via_server_or_file(
        &mut stdout,
        PrivacyAnswers {
            usage: true,
            errors: true,
        },
        state_dir.path(),
    );
    server.join().unwrap();
    let state = state_file(state_dir.path());
    assert_eq!(state["usage"], "granted");
    assert_eq!(state["errors"], "granted");
    let shown = String::from_utf8(stdout).unwrap();
    assert!(shown.contains("(FORBIDDEN)"), "got: {shown}");
}
