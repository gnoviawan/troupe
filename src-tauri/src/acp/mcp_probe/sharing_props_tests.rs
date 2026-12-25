//! Which callers share a probe (gh-1214, gh-1339).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

use super::*;
use crate::acp::mcp_oauth::{delete_stored_token, store_token, tests::TokenDirGuard, StoredToken};

const PATHS: [&str; 2] = ["/one", "/two"];
const KEYS: [&str; 2] = ["red", "blue"];

/// A server config: its path, its API key and its name.
type Asked = (usize, usize, bool);

#[derive(Debug, Clone)]
enum Step {
    /// A client asks for a probe.
    Ask(Asked),
    /// A client that waits for a probe goes away.
    Leave(prop::sample::Index),
    SignIn(usize),
    SignOut(usize),
    /// The server answers the last request of one probe.
    Answer(prop::sample::Index),
}

fn step() -> impl Strategy<Value = Step> {
    let any_index = any::<prop::sample::Index>;
    prop_oneof![
        6 => (0..2usize, 0..2usize, prop::bool::weighted(0.2)).prop_map(Step::Ask),
        1 => any_index().prop_map(Step::Leave),
        1 => (0..2usize).prop_map(Step::SignIn),
        1 => (0..2usize).prop_map(Step::SignOut),
        2 => any_index().prop_map(Step::Answer),
    ]
}

/// What the server saw of each probe, in the order they reached `tools/list`, and the gate that
/// holds each answer back.
type Seen = Arc<Mutex<Vec<(String, Arc<Semaphore>)>>>;

fn header(headers: &HeaderMap, name: &str) -> String {
    let value = headers.get(name).and_then(|value| value.to_str().ok());
    value.unwrap_or("none").to_owned()
}

/// Answers `tools/list` with one tool, named after the probe's number and what it was sent.
async fn answer(seen: Seen, uri: Uri, headers: HeaderMap, body: String) -> Response {
    let request: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    let result = match request["method"].as_str() {
        Some("initialize") => serde_json::json!({
            "protocolVersion": request["params"]["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "held", "version": "1" },
        }),
        Some("tools/list") => {
            let sent = (header(&headers, "authorization"), header(&headers, "x-key"));
            let gate = Arc::new(Semaphore::new(0));
            let name = {
                let mut seen = seen.lock();
                let name = format!("{} {} {} {}", seen.len(), uri.path(), sent.0, sent.1);
                seen.push((name.clone(), gate.clone()));
                name
            };
            let _open = gate.acquire().await;
            serde_json::json!({ "tools": [{ "name": name, "inputSchema": { "type": "object" } }] })
        }
        _ => return StatusCode::ACCEPTED.into_response(),
    };
    let reply = serde_json::json!({ "jsonrpc": "2.0", "id": request["id"], "result": result });
    axum::Json(reply).into_response()
}

async fn serve() -> (String, Seen) {
    let seen = Seen::default();
    let state = seen.clone();
    let handler = move |uri, headers, body| answer(state.clone(), uri, headers, body);
    let mut app = axum::Router::new();
    for path in PATHS {
        app = app.route(path, axum::routing::post(handler.clone()));
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("a port");
    let base = format!("http://{}", listener.local_addr().expect("an address"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    (base, seen)
}

/// A probe the model expects to be running.
struct Running {
    asked: Asked,
    /// How often its server's token had changed when it started.
    changes: usize,
    name: String,
    gate: Arc<Semaphore>,
    callers: Vec<JoinHandle<ProbeResult>>,
}

async fn until(what: &str, mut done: impl FnMut() -> bool) -> Result<(), TestCaseError> {
    for _ in 0..4000 {
        if done() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    Err(TestCaseError::fail(format!("never happened: {what}")))
}

/// How many probes of this test's server the host counts as running.
fn in_flight(base: &str) -> usize {
    let running = IN_FLIGHT_PROBES.lock();
    let ours = |url: &String| url.starts_with(base);
    let ours = running
        .keys()
        .filter(|(server, _)| server.url.as_ref().is_some_and(ours));
    ours.count()
}

/// Lets the server answer `probe`. Every client that still waits gets that answer, and `left`
/// probes keep running.
async fn finish(base: &str, probe: Running, left: usize) -> Result<(), TestCaseError> {
    probe.gate.add_permits(1);
    for caller in probe.callers {
        let result = caller.await.expect("a result");
        let tools: Vec<_> = result.tools.iter().map(|tool| &tool.name).collect();
        prop_assert_eq!(tools, vec![&probe.name], "{:?}", result.error);
    }
    // It ends without a client too.
    until("a probe ends", || in_flight(base) == left).await
}

fn config(base: &str, (path, key, renamed): Asked) -> McpServerConfig {
    McpServerConfig {
        r#type: Some("http".to_owned()),
        name: if renamed { "renamed" } else { "server" }.to_owned(),
        command: None,
        args: Vec::new(),
        env: Vec::new(),
        url: Some(format!("{base}{}", PATHS[path])),
        headers: vec![McpNameValuePair {
            name: "x-key".to_owned(),
            value: KEYS[key].to_owned(),
        }],
    }
}

async fn check(steps: Vec<Step>) -> Result<(), TestCaseError> {
    let (base, seen) = serve().await;
    let mut running: Vec<Running> = Vec::new();
    let mut tokens = HashMap::new();
    let mut changes = [0; PATHS.len()];
    let mut started = 0;
    for (at, step) in steps.into_iter().enumerate() {
        match step {
            Step::Ask(asked) => {
                let (path, key, _) = asked;
                let caller = tokio::spawn(join_or_start_probe(config(&base, asked)));
                let same =
                    |probe: &&mut Running| probe.asked == asked && probe.changes == changes[path];
                if let Some(probe) = running.iter_mut().find(same) {
                    probe.callers.push(caller);
                    continue;
                }
                started += 1;
                until("a new probe starts", || seen.lock().len() == started).await?;
                let (name, gate) = seen.lock()[started - 1].clone();
                let token = tokens.get(&path).map_or("none", String::as_str);
                let sent = format!("{} {} {token} {}", started - 1, PATHS[path], KEYS[key]);
                prop_assert_eq!(&name, &sent, "the server got something else");
                running.push(Running {
                    asked,
                    changes: changes[path],
                    name,
                    gate,
                    callers: vec![caller],
                });
            }
            Step::Leave(index) => {
                let waited = running.iter_mut().filter(|probe| !probe.callers.is_empty());
                let mut waited: Vec<_> = waited.collect();
                if !waited.is_empty() {
                    let callers = &mut index.get_mut(&mut waited[..]).callers;
                    let caller = callers.remove(index.index(callers.len()));
                    caller.abort();
                    prop_assert!(caller.await.is_err());
                }
            }
            Step::SignIn(path) => {
                let url = format!("{base}{}", PATHS[path]);
                let token = StoredToken {
                    access_token: format!("token-{at}"),
                    refresh_token: None,
                    expires_at: None,
                    client_id: "client".to_owned(),
                    issuer: url.clone(),
                    server_url: url.clone(),
                };
                store_token(&url, &token).expect("stored");
                tokens.insert(path, format!("Bearer token-{at}"));
                changes[path] += 1;
            }
            Step::SignOut(path) => {
                delete_stored_token(&format!("{base}{}", PATHS[path])).expect("removed");
                tokens.remove(&path);
                changes[path] += 1;
            }
            Step::Answer(index) => {
                if !running.is_empty() {
                    let probe = running.remove(index.index(running.len()));
                    finish(&base, probe, running.len()).await?;
                }
            }
        }
    }
    while let Some(probe) = running.pop() {
        finish(&base, probe, running.len()).await?;
    }
    prop_assert_eq!(seen.lock().len(), started, "a probe too many");
    Ok(())
}

proptest! {
    // A failing case waits for a timeout, so shrinking it needs a limit.
    #![proptest_config(ProptestConfig { cases: 48, max_shrink_time: 20_000, ..ProptestConfig::default() })]

    /// Clients share a probe when they ask for the same config while it runs, and the server's
    /// token hasn't changed since it started. Each one gets the answer to its own config and to
    /// the token of the moment it asked, whoever else leaves.
    #[test]
    fn clients_share_only_a_probe_that_is_still_right(
        steps in prop::collection::vec(step(), 1..14),
    ) {
        let _tokens = TokenDirGuard::new("probe-sharing");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
        runtime.expect("a runtime").block_on(check(steps))?;
    }
}
