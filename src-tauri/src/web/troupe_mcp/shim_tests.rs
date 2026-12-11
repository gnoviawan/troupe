use std::sync::Arc;

use serde_json::{json, Value};

use super::shim::{
    invocation, launcher_script, offline_initialize, refusal_message, relay, sse_messages, SHIM_ARG,
};
use super::{discovery, settings};

fn lines(messages: &[Value]) -> Vec<u8> {
    messages
        .iter()
        .map(|message| format!("{message}\n"))
        .collect::<String>()
        .into_bytes()
}

async fn run(messages: &[Value], discovery_file: &std::path::Path) -> Vec<Value> {
    let input = lines(messages);
    let mut output = Vec::new();
    let code = relay(&input[..], &mut output, discovery_file).await;
    assert_eq!(code, 0);
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn initialize() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "claude-code", "version": "2.4.1"}}})
}

#[test]
fn the_helper_runs_only_with_its_flag_and_a_file() {
    let args = |list: &[&str]| {
        list.iter()
            .map(|arg| (*arg).to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        invocation(&args(&[
            "troupe",
            SHIM_ARG,
            "/state/mcp-endpoint.json",
            "mcp"
        ])),
        Some("/state/mcp-endpoint.json".into())
    );
    assert_eq!(invocation(&args(&["troupe", SHIM_ARG])), None);
    assert_eq!(invocation(&args(&["troupe", "mcp"])), None);
}

#[test]
fn sse_bodies_yield_their_json_messages_and_skip_priming_events() {
    let body = "id: 0\nretry: 3000\ndata:\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n\n";
    assert_eq!(
        sse_messages(body),
        vec![json!({"jsonrpc": "2.0", "id": 1, "result": {}})]
    );
}

#[test]
fn refusals_say_what_to_do() {
    assert!(refusal_message(reqwest::StatusCode::UNAUTHORIZED, "").contains("Open Troupe"));
    assert_eq!(
        refusal_message(
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
            r#"{"error":"Troupe MCP is turned off.","code":"MCP_OFF"}"#
        ),
        "Troupe MCP is turned off."
    );
}

#[test]
fn an_offline_initialize_keeps_the_clients_version_and_explains() {
    let reply = offline_initialize(&initialize(), json!(1));
    assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
    assert!(reply["result"]["instructions"]
        .as_str()
        .unwrap()
        .contains("Settings → Troupe MCP"));
}

#[test]
fn the_launcher_runs_the_app_with_the_helper_flag() {
    let script = launcher_script(
        std::path::Path::new("/Applications/Troupe's.app/troupe"),
        std::path::Path::new("/state/mcp-endpoint.json"),
    );
    if cfg!(windows) {
        assert!(script.contains(SHIM_ARG));
    } else {
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script.contains(&format!(
            "exec '/Applications/Troupe'\\''s.app/troupe' {SHIM_ARG} '/state/mcp-endpoint.json' \"$@\""
        )));
    }
}

#[tokio::test]
async fn while_troupe_is_closed_initialize_succeeds_and_calls_explain() {
    let dir = tempfile::tempdir().unwrap();
    let file = discovery::path(dir.path());
    let replies = run(
        &[
            initialize(),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        ],
        &file,
    )
    .await;
    assert_eq!(
        replies.len(),
        2,
        "the notification gets no reply: {replies:?}"
    );
    assert_eq!(replies[0]["id"], 1);
    assert!(replies[0]["result"]["capabilities"]["tools"].is_object());
    assert_eq!(replies[1]["id"], 2);
    assert!(replies[1]["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Troupe is not running"));
}

#[tokio::test]
async fn the_helper_relays_to_the_local_listener_with_the_discovered_token() {
    let _switch = super::tests::SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let relay_sink = Arc::new(crate::web::WsRelaySink::new());
    let acp = Arc::new(crate::acp::AcpManager::new(vec![]));
    crate::acp::thread_control::install(&acp, &relay_sink, &tokio::runtime::Handle::current());
    std::mem::forget(acp);

    let dir = tempfile::tempdir().unwrap();
    let listener = super::local::LocalListener::default();
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    listener
        .start(dir.path(), port)
        .await
        .expect("the listener starts");
    let file = discovery::path(dir.path());
    let endpoint = discovery::read(&file).expect("the discovery file is written");
    assert_eq!(endpoint.pid, std::process::id());

    let replies = run(
        &[
            initialize(),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        ],
        &file,
    )
    .await;
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert!(replies[0]["result"]["instructions"]
        .as_str()
        .is_some_and(|text| text.contains("list_projects")));
    assert!(replies[1]["result"]["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty()));

    listener.stop();
    assert!(
        discovery::read(&file).is_none(),
        "stopping removes the discovery file"
    );
}

#[tokio::test]
async fn a_session_opens_once_troupe_starts_after_an_offline_initialize() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let _switch = super::tests::SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let relay_sink = Arc::new(crate::web::WsRelaySink::new());
    let acp = Arc::new(crate::acp::AcpManager::new(vec![]));
    crate::acp::thread_control::install(&acp, &relay_sink, &tokio::runtime::Handle::current());
    std::mem::forget(acp);

    let dir = tempfile::tempdir().unwrap();
    let file = discovery::path(dir.path());
    let (mut to_helper, helper_in) = tokio::io::duplex(64 * 1024);
    let (helper_out, from_helper) = tokio::io::duplex(64 * 1024);
    let relay_file = file.clone();
    let helper =
        tokio::spawn(
            async move { relay(BufReader::new(helper_in), helper_out, &relay_file).await },
        );
    let mut replies = BufReader::new(from_helper).lines();
    let send = |message: Value| format!("{message}\n");

    // Troupe is closed: the helper answers initialize itself.
    to_helper
        .write_all(send(initialize()).as_bytes())
        .await
        .unwrap();
    let offline: Value =
        serde_json::from_str(&replies.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(offline["id"], 1);
    let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    to_helper
        .write_all(send(initialized).as_bytes())
        .await
        .unwrap();

    // Troupe starts; the next call must work without the AI tool reconnecting.
    let listener = super::local::LocalListener::default();
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    listener
        .start(dir.path(), port)
        .await
        .expect("the listener starts");
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    to_helper.write_all(send(list).as_bytes()).await.unwrap();
    let tools: Value = serde_json::from_str(&replies.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(tools["id"], 2);
    assert!(
        tools["result"]["tools"]
            .as_array()
            .is_some_and(|tools| !tools.is_empty()),
        "the helper opened a session with Troupe first: {tools}"
    );

    drop(to_helper);
    assert_eq!(helper.await.unwrap(), 0, "the helper exits cleanly");
    listener.stop();
}
