//! The offer, against small fake agents that run as real processes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_client_protocol::v1::schema::{McpServer, McpServerStdio};
use agent_client_protocol::{Agent, Builder, Client, ConnectionTo, UntypedMessage};
use serde_json::{json, Value};

use super::wire::Offer;
use crate::acp::agent_process::TreeKillAgent;

/// Logs each start and each line it reads to `$1`, and answers a v1
/// `initialize`. `$offer` decides about a v2 one.
const AGENT: &str = r#"
log=$1
echo "start" >> "$log"
id_of() { printf '%s' "$1" | sed -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/'; }
say() { printf '%s\n' "$1"; }
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$log"
  case "$line" in
    *'"protocolVersion":2'*) offer "$(id_of "$line")" ;;
    *'"initialize"'*) say "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"protocolVersion\":1}}" ;;
    *'"session/prompt"'*) prompt "$(id_of "$line")" ;;
  esac
done
"#;

struct Ran {
    answers: Vec<Result<Value, agent_client_protocol::Error>>,
    log: Vec<String>,
}

/// Connect to an agent whose shell functions are `functions`, as the host
/// does, and send `requests` one after the other.
async fn run(functions: &str, limit: Duration, requests: &[(&'static str, Value)]) -> Ran {
    let dir = tempfile::tempdir().expect("a folder");
    let log = dir.path().join("log");
    let agent = TreeKillAgent::new(script(&format!("{functions}\n{AGENT}"), &log)).with_v2_offer(
        Some(Offer {
            initialize: json!({ "protocolVersion": 1, "clientInfo": { "name": "troupe" } }),
            limit,
        }),
    );
    let connection =
        Builder::new(Client).connect_with(agent, async move |cx: ConnectionTo<Agent>| {
            let mut answers = Vec::new();
            for (method, params) in requests {
                let request = UntypedMessage::new(method, params)?;
                answers.push(cx.send_request(request).block_task().await);
            }
            Ok(answers)
        });
    let answers = tokio::time::timeout(Duration::from_secs(30), connection)
        .await
        .expect("nothing hangs");
    let log = std::fs::read_to_string(&log).expect("the log");
    Ran {
        answers: answers.unwrap_or_else(|error| vec![Err(error)]),
        log: log.lines().map(str::to_owned).collect(),
    }
}

fn script(script: &str, log: &Path) -> McpServer {
    McpServer::Stdio(
        McpServerStdio::new("fake-agent", PathBuf::from("sh")).args(vec![
            "-c".to_owned(),
            script.to_owned(),
            "fake-agent".to_owned(),
            log.display().to_string(),
        ]),
    )
}

fn initialize() -> (&'static str, Value) {
    let params = json!({ "protocolVersion": 1, "clientInfo": { "name": "troupe" } });
    ("initialize", params)
}

/// The agent ran twice, and the second process only ever read v1.
fn assert_started_again_on_v1(ran: &Ran) {
    let starts: Vec<usize> = ran
        .log
        .iter()
        .enumerate()
        .filter(|(_, line)| *line == "start")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(starts.len(), 2, "{:?}", ran.log);
    let second = &ran.log[starts[1] + 1..];
    assert_eq!(second.len(), 1, "{second:?}");
    let asked: Value = serde_json::from_str(&second[0]).unwrap();
    assert_eq!(asked["params"], initialize().1);
    assert_eq!(ran.answers[0].as_ref().unwrap()["protocolVersion"], 1);
}

const LONG: Duration = Duration::from_secs(20);

#[tokio::test]
async fn an_agent_that_answers_v1_starts_again_as_if_never_asked() {
    let old =
        r#"offer() { say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"result\":{\"protocolVersion\":1}}"; }"#;
    assert_started_again_on_v1(&run(old, LONG, &[initialize()]).await);
}

#[tokio::test]
async fn an_agent_that_refuses_the_offer_starts_again() {
    let refuses = r#"offer() { say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"error\":{\"code\":-32022,\"message\":\"no\"}}"; }"#;
    assert_started_again_on_v1(&run(refuses, LONG, &[initialize()]).await);
}

#[tokio::test]
async fn an_agent_that_exits_on_the_offer_starts_again() {
    assert_started_again_on_v1(&run("offer() { exit 1; }", LONG, &[initialize()]).await);
}

#[tokio::test]
async fn an_agent_that_never_answers_the_offer_starts_again() {
    let silent = "offer() { :; }";
    let limit = Duration::from_millis(500);
    assert_started_again_on_v1(&run(silent, limit, &[initialize()]).await);
}

const TAKES_V2: &str = r#"offer() {
  say '{"jsonrpc":"2.0","method":"_early","params":{}}'
  say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"method\":null,\"error\":null,\"result\":{\"protocolVersion\":2,\"info\":{\"name\":\"fake\"},\"capabilities\":{\"session\":{}}}}"
}
tell() { say "{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"s\",\"update\":$1}}"; }
"#;

fn prompt() -> (&'static str, Value) {
    ("session/prompt", json!({ "sessionId": "s", "prompt": [] }))
}

#[tokio::test]
async fn an_agent_that_takes_v2_keeps_its_process() {
    let works = r#"prompt() {
  say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"result\":{\"messageId\":\"m\"}}"
  tell '{"sessionUpdate":"state_update","state":"running"}'
  sleep 0.2
  tell '{"sessionUpdate":"state_update","state":"idle","stopReason":"max_tokens"}'
}"#;
    let ran = run(
        &format!("{TAKES_V2}{works}"),
        LONG,
        &[initialize(), prompt()],
    )
    .await;
    let initialized = ran.answers[0].as_ref().unwrap();
    assert_eq!(initialized["protocolVersion"], 1);
    assert_eq!(initialized["agentInfo"]["name"], "fake");
    assert_eq!(
        ran.answers[1].as_ref().unwrap(),
        &json!({ "stopReason": "max_tokens" })
    );
    assert_eq!(ran.log.iter().filter(|line| *line == "start").count(), 1);
}

#[tokio::test]
async fn a_prompt_does_not_outlive_its_agent() {
    let dies = r#"prompt() {
  say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"result\":{\"messageId\":\"m\"}}"
  exit 3
}"#;
    let ran = run(
        &format!("{TAKES_V2}{dies}"),
        LONG,
        &[initialize(), prompt()],
    )
    .await;
    assert!(ran.answers.last().unwrap().is_err());
}
