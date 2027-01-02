//! The offer, against small fake agents that run as real processes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::{EnvVariable, McpServer, McpServerStdio};
use agent_client_protocol::{Agent, Builder, Client, ConnectionTo, UntypedMessage};
use serde_json::{json, Value};

use super::wire::{find_program_of, Offer};
use crate::acp::agent_process::TreeKillAgent;

/// Logs each start and each line it reads to `$1`, and answers a v1
/// `initialize`. `offer` decides about a v2 one, and `bye` runs at the end.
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
bye 2>/dev/null
"#;

struct Ran {
    answers: Vec<Result<Value, agent_client_protocol::Error>>,
    log: Vec<String>,
    /// How often the offer counted as refused.
    refused: usize,
}

/// Connect to an agent whose shell functions are `functions`, as the host
/// does, send `requests` at once and wait for all the answers.
async fn run(functions: &str, limit: Duration, requests: &[(&'static str, Value)]) -> Ran {
    run_with_grace(functions, limit, Duration::from_secs(10), requests).await
}

async fn run_with_grace(
    functions: &str,
    limit: Duration,
    exit_grace: Duration,
    requests: &[(&'static str, Value)],
) -> Ran {
    let dir = tempfile::tempdir().expect("a folder");
    let log = dir.path().join("log");
    let server = script(&format!("{functions}\n{AGENT}"), &log);
    let refused = Arc::new(AtomicUsize::new(0));
    let offer = Offer {
        initialize: json!({ "protocolVersion": 1, "clientInfo": { "name": "troupe" } }),
        limit,
        find_program: find_program_of(&server),
        refused: {
            let refused = refused.clone();
            Arc::new(move || {
                refused.fetch_add(1, Ordering::SeqCst);
            })
        },
    };
    let agent = TreeKillAgent::new(server)
        .with_exit_grace(exit_grace)
        .with_v2_offer(Some(offer));
    let connection =
        Builder::new(Client).connect_with(agent, async move |cx: ConnectionTo<Agent>| {
            let mut sent = Vec::new();
            for (method, params) in requests {
                sent.push(cx.send_request(UntypedMessage::new(method, params)?));
            }
            let mut answers = Vec::new();
            for request in sent {
                answers.push(request.block_task().await);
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
        refused: refused.load(Ordering::SeqCst),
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

/// The agent process gets its `PATH` with the variables filled in.
#[test]
fn programs_are_found_through_a_variable_in_the_path_of_the_agent() {
    let agent = |path: &str| {
        let env = vec![EnvVariable::new("PATH", path)];
        McpServer::Stdio(McpServerStdio::new("fake-agent", PathBuf::from("sh")).env(env))
    };
    let found = find_program_of(&agent("/nowhere:$PATH"))("sh", None);
    assert!(found.expect("sh").ends_with("sh"));
    assert_eq!(
        find_program_of(&agent("$PATH"))("sh", Some("/nowhere")),
        None
    );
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
    assert_eq!(ran.refused, 1);
}

const LONG: Duration = Duration::from_secs(20);

#[tokio::test]
async fn an_agent_that_answers_v1_starts_again_as_if_never_asked() {
    let old =
        r#"offer() { say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"result\":{\"protocolVersion\":1}}"; }"#;
    assert_started_again_on_v1(&run(old, LONG, &[initialize()]).await);
}

/// Two at once fight over files that the agent cleans up when it ends.
#[tokio::test]
async fn the_second_process_waits_for_the_end_of_the_first() {
    for (grace, needs) in [(10, "1"), (1, "0.1")] {
        let slow = format!(
            r#"offer() {{ say "{{\"jsonrpc\":\"2.0\",\"id\":$1,\"result\":{{\"protocolVersion\":1}}}}"; }}
bye() {{ sleep {needs}; echo "end" >> "$log"; }}"#
        );
        let grace = Duration::from_secs(grace);
        let ran = run_with_grace(&slow, LONG, grace, &[initialize()]).await;
        let steps: Vec<&str> = ran
            .log
            .iter()
            .map(String::as_str)
            .filter(|line| ["start", "end"].contains(line))
            .collect();
        assert_eq!(steps[..3], ["start", "end", "start"], "{grace:?}");
    }
}

#[tokio::test]
async fn a_process_that_does_not_end_is_gone_before_the_second_starts() {
    let stays = r#"kill -0 "$(cat "$1.pid" 2>/dev/null)" 2>/dev/null && echo "two at once" >> "$1"
echo $$ > "$1.pid"
offer() { say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"result\":{\"protocolVersion\":1}}"; }
bye() { sleep 20; }"#;
    let grace = Duration::from_secs(1);
    let ran = run_with_grace(stays, LONG, grace, &[initialize()]).await;
    assert_started_again_on_v1(&ran);
    assert!(
        !ran.log.contains(&"two at once".to_owned()),
        "{:?}",
        ran.log
    );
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
    assert_eq!(ran.refused, 0);
}

/// Claude at work on a prompt gets a steer and does `on_steer`. What the host
/// reads for the prompt and for the steer.
async fn steered(on_steer: &str) -> [Result<Value, agent_client_protocol::Error>; 2] {
    let claude = TAKES_V2.replace("fake", super::CLAUDE);
    let works = r#"prompt() {
  asked=$((asked + 1))
  if [ "$asked" = 1 ]; then
    say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"result\":{\"messageId\":\"m\"}}"
  else
    on_steer "$1"
    tell '{"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}'
  fi
}"#;
    let steer = json!({ "sessionId": "s", "prompt": [] });
    let ran = run(
        &format!("{claude}{works}\non_steer() {{ {on_steer}; }}"),
        LONG,
        &[initialize(), prompt(), ("_session/steering", steer)],
    )
    .await;
    let [_, prompt, steer] = ran.answers.try_into().expect("three answers");
    [prompt, steer]
}

#[tokio::test]
async fn a_steer_the_agent_refuses_fails() {
    let refuses =
        r#"say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"error\":{\"code\":-32602,\"message\":\"no\"}}""#;
    let [prompt, steer] = steered(refuses).await;
    assert_eq!(prompt.unwrap(), json!({ "stopReason": "end_turn" }));
    assert_eq!(i32::from(steer.unwrap_err().code), -32602);
}

#[tokio::test]
async fn the_host_does_not_wait_for_the_model_to_read_a_steer() {
    let [prompt, steer] = steered("sleep 2").await;
    assert_eq!(prompt.unwrap(), json!({ "stopReason": "end_turn" }));
    assert_eq!(steer.unwrap(), json!({ "outcome": "injected" }));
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

/// The Codex adapter works in front of the bridge, and in front of the v1
/// process that follows a refused offer.
#[tokio::test]
async fn the_codex_adapter_stays_on_with_a_v2_offer() {
    let agent = r#"
id_of() { printf '%s' "$1" | sed -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/'; }
echo "$CODEX_CONFIG" >> "$log"
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$log"
  case "$line" in
    *'"protocolVersion":2'*) offer "$(id_of "$line")" ;;
    *'"initialize"'*) say "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"protocolVersion\":1}}" ;;
    *'"_session/steering"'*) say "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"outcome\":\"failed\"}}" ;;
  esac
done
"#;
    let refuses = r#"offer() { say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"error\":{\"code\":-32022,\"message\":\"no\"}}"; }"#;
    for offer in [TAKES_V2, refuses] {
        let dir = tempfile::tempdir().expect("a folder");
        let log = dir.path().join("log");
        let body = format!("log=$1\nsay() {{ printf '%s\\n' \"$1\"; }}\n{offer}\n{agent}");
        let server = script(&body, &log);
        let config: crate::acp::config::AgentConfig = serde_json::from_value(json!({
            "configId": "acp-registry:codex-acp", "name": "a", "command": "a", "args": [], "env": {}
        }))
        .expect("a config");
        let connection = TreeKillAgent::new(server.clone())
            .with_vendor(crate::acp::vendor::Setup::of(&config, false, false))
            .with_v2_offer(Some(Offer {
                initialize: initialize().1,
                limit: LONG,
                find_program: find_program_of(&server),
                refused: Arc::new(|| {}),
            }));
        let talk = Builder::new(Client).connect_with(
            connection,
            async move |cx: ConnectionTo<Agent>| {
                let (method, params) = initialize();
                cx.send_request(UntypedMessage::new(method, params)?)
                    .block_task()
                    .await?;
                let steer = UntypedMessage::new("_session/steering", prompt().1)?;
                Ok(cx.send_request(steer).block_task().await)
            },
        );
        let steered = tokio::time::timeout(Duration::from_secs(30), talk)
            .await
            .expect("nothing hangs")
            .expect("a connection");
        assert!(steered.is_err(), "a failed steer is an error");
        let log = std::fs::read_to_string(&log).expect("the log");
        assert!(log.contains("\"protocolVersion\":2"), "{log}");
        assert!(log.contains("thread_unload_delay_secs"), "{log}");
        assert!(log.contains("promptRequired"), "{log}");
    }
}
