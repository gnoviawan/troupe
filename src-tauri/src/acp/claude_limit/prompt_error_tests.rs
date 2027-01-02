//! Limits that arrive only as a prompt error, and the quota and auth reports
//! of a running Claude agent, through the real driver.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use serde_json::{json, Value};

use super::real_loop_tests::{eventually, now_secs, PROJECT};
use super::schedule::Schedule;
use super::supervisor::Supervisor;
use super::{ClaudeLimitHandle, CLAUDE_CONFIG_ID};
use crate::acp::claude_accounts::usage::ClaudeAccountUsage;
use crate::acp::claude_agent::{ClaudeAgentService, ClaudeUsageProbe};
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::manager::real_loop_tests::{find_python, MOCK_AGENT, SKIP_ENV, TIMEOUT_TEST_LOCK};
use crate::acp::manager::SessionCreationContext;
use crate::acp::session_persistence::SessionPersistence;
use crate::acp::{AcpManager, SpawnScope};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnRequest, TurnOrigin};
use crate::web::sink::{AcpEvent, EventSink};
use crate::web::WsRelaySink;

/// `script:<json>` sends each notification of `notify` and then ends the turn
/// with `error`, or normally. `MOCK_EARLY` is sent before `initialize` is
/// answered.
const SCRIPT: &str = r#"        if text.startswith("script:"):
            script = json.loads(text[len("script:"):])
            for note in script.get("notify", []):
                if note["method"] == "session/update":
                    note["params"]["sessionId"] = msg["params"]["sessionId"]
                send(dict(note, jsonrpc="2.0"))
            if "error" in script:
                send({"jsonrpc": "2.0", "id": rid, "error": script["error"]})
            else:
                send({"jsonrpc": "2.0", "id": rid, "result": {"stopReason": "end_turn"}})
        elif text == "ok":"#;

const EARLY: &str = r#"    elif method == "initialize":
        for note in json.loads(os.environ.get("MOCK_EARLY", "[]")):
            send(dict(note, jsonrpc="2.0"))
        time.sleep(0.2 if "MOCK_EARLY" in os.environ else 0)"#;

/// `rate_limits` per account dir name, and how often each was probed.
#[derive(Default)]
struct Probe {
    limits: parking_lot::Mutex<HashMap<String, Value>>,
    calls: parking_lot::Mutex<HashMap<String, usize>>,
}

#[async_trait::async_trait]
impl ClaudeUsageProbe for Probe {
    async fn probe(&self, config_dir: Option<&Path>) -> Result<String, String> {
        let key = config_dir
            .and_then(|dir| dir.file_name()?.to_str())
            .unwrap_or("default")
            .to_string();
        *self.calls.lock().entry(key.clone()).or_default() += 1;
        let limits = self.limits.lock().get(&key).cloned().unwrap_or(json!({}));
        Ok(json!({
            "subscription_type": "max",
            "rate_limits_available": true,
            "rate_limits": limits,
        })
        .to_string())
    }
}

#[derive(Default)]
struct Recorded(parking_lot::Mutex<Vec<(String, Value)>>);

impl EventSink for Recorded {
    fn emit(&self, event: &AcpEvent) {
        self.0
            .lock()
            .push((event.type_.to_string(), event.payload.clone()));
    }
}

struct Host {
    dir: tempfile::TempDir,
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    events: Arc<Recorded>,
    probe: Arc<Probe>,
    spare: String,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

fn iso(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0)
        .unwrap()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn window(percent: f64, resets_at: i64) -> Value {
    json!({ "utilization": percent, "resets_at": iso(resets_at) })
}

fn rejected(kind: &str, resets_at: i64) -> Value {
    json!({ "status": "rejected", "resetsAt": resets_at, "rateLimitType": kind })
}

fn quota_error(data: Value) -> Value {
    json!({ "code": -32003, "message": "You've hit your 5-hour limit", "data": data })
}

fn usage_update(limit: Value) -> Value {
    json!({ "method": "session/update", "params": { "update": {
        "sessionUpdate": "usage_update", "used": 10, "size": 100,
        "_meta": { "_claude/rateLimit": limit } } } })
}

async fn host() -> Option<Host> {
    let Some(python) = find_python() else {
        assert_eq!(std::env::var(SKIP_ENV).as_deref(), Ok("1"), "needs python3");
        return None;
    };
    let serial = TIMEOUT_TEST_LOCK.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let mut claude = ClaudeAgentService::with_logins_for_test(&state, &[]);
    let spare = claude.insert_profile("Spare").unwrap().id;
    claude.set_auto_switch(true).unwrap();
    let probe = Arc::new(Probe::default());
    claude.set_usage_probe_for_test(probe.clone());

    let package = state.join(
        "acp-registry-binaries/claude-acp/node_modules/@agentclientprotocol/claude-agent-acp",
    );
    std::fs::create_dir_all(package.join("dist")).unwrap();
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"@agentclientprotocol/claude-agent-acp","version":"0.120.1","bin":{"claude-agent-acp":"dist/index.js"}}"#,
    )
    .unwrap();
    let script = dir.path().join("mock_agent.py");
    let mock = MOCK_AGENT
        .replacen(r#"        if text == "ok":"#, SCRIPT, 1)
        .replacen(r#"    elif method == "initialize":"#, EARLY, 1);
    std::fs::write(&script, mock).unwrap();
    std::fs::write(
        package.join("dist/index.js"),
        format!(
            "const child = require('child_process').spawn({python:?}, ['-u', {script:?}], {{ stdio: 'inherit' }});\nchild.on('exit', (code) => process.exit(code ?? 1));\n",
            script = script.to_string_lossy()
        ),
    )
    .unwrap();

    let persistence = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(64, persistence.clone()));
    let events = Arc::new(Recorded::default());
    let (handle, inbox) = ClaudeLimitHandle::channel();
    let acp = Arc::new(AcpManager::with_persistence_and_claude_agent(
        vec![relay.clone(), handle.sink(), events.clone()],
        persistence,
        Arc::new(claude),
    ));
    acp.set_claude_limit(handle);
    tokio::spawn(
        Supervisor::new(
            acp.clone(),
            relay.clone(),
            Schedule::load(None),
            Duration::ZERO,
            inbox.clock,
            inbox.limited,
        )
        .run(inbox.rx),
    );
    Some(Host {
        dir,
        acp,
        relay,
        events,
        probe,
        spare,
        _serial: serial,
    })
}

impl Host {
    fn limits(&self, account: &str, limits: Value) {
        self.probe.limits.lock().insert(account.to_string(), limits);
    }

    fn full_spare(&self) {
        self.limits(
            &self.spare,
            json!({ "five_hour": window(100.0, now_secs() + 600) }),
        );
    }

    fn config(&self, env: &[(&str, String)]) -> AgentConfig {
        let entrypoint = self.dir.path().join(
            "state/acp-registry-binaries/claude-acp/node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js",
        );
        let mut vars = HashMap::from([("MOCK_RESUME_OK".to_string(), "1".to_string())]);
        vars.extend(env.iter().map(|(k, v)| ((*k).to_string(), v.clone())));
        AgentConfig {
            config_id: Some(CLAUDE_CONFIG_ID.to_string()),
            name: "Claude Agent".to_string(),
            command: "node".to_string(),
            args: vec![entrypoint.to_string_lossy().to_string()],
            env: vars,
            allow_terminal: false,
        }
    }

    async fn open(&self, env: &[(&str, String)]) -> (AgentId, SessionId) {
        self.open_with(self.config(env)).await
    }

    async fn open_with(&self, config: AgentConfig) -> (AgentId, SessionId) {
        let scope = SpawnScope {
            project_id: Some(PROJECT.to_string()),
            ..SpawnScope::default()
        };
        let agent = self
            .acp
            .spawn_with_command_id(config, None, scope)
            .await
            .expect("the mock agent spawns")
            .agent_id;
        let session = self
            .acp
            .new_session_with_context(
                &agent,
                self.dir.path().to_string_lossy().to_string(),
                vec![],
                SessionCreationContext {
                    project_id: Some(PROJECT.to_string()),
                    ..SessionCreationContext::default()
                },
            )
            .await
            .expect("mock session")
            .session_id;
        (agent, session)
    }

    /// Run one scripted turn, then wait until the supervisor handled what it
    /// reported.
    async fn run(&self, (agent, session): &(AgentId, SessionId), script: Value) {
        let blocks = vec![ContentBlock::Text(TextContent::new(format!(
            "script:{script}"
        )))];
        let _ = run_prompt_turn(
            &self.acp,
            &self.relay,
            PromptTurnRequest {
                agent_id: agent.clone(),
                session_id: session.clone(),
                content: blocks.clone(),
                record_content: blocks,
                turn_id: Some(format!("client-turn-{}", uuid::Uuid::new_v4())),
                origin: TurnOrigin::User,
            },
        )
        .await;
        let other = SessionId("no-such-chat".to_string());
        self.acp
            .claude_limit()
            .unwrap()
            .set_resume(other, None)
            .await
            .unwrap();
    }

    fn of(&self, kind: &str) -> Vec<Value> {
        self.events
            .0
            .lock()
            .iter()
            .filter(|(k, _)| k == kind)
            .map(|(_, payload)| payload.clone())
            .collect()
    }

    fn reached(&self) -> Vec<Value> {
        self.of("acp:usage_update")
            .into_iter()
            .filter_map(|update| update.get("limitReached").cloned())
            .collect()
    }

    fn scheduled(&self) -> Vec<i64> {
        self.of("acp:claude_limit_action")
            .iter()
            .filter(|action| action["action"] == "resume_scheduled")
            .map(|action| action["at"].as_i64().unwrap() / 1000)
            .collect()
    }

    fn probes(&self) -> usize {
        self.probe.calls.lock().get("default").copied().unwrap_or(0)
    }

    async fn usage(&self) -> ClaudeAccountUsage {
        let usage = self.acp.claude_agent().accounts_usage(false).await.unwrap();
        usage
            .into_iter()
            .find(|u| u.account_id == "default")
            .unwrap()
    }

    async fn stop(&self) {
        for agent in self.acp.list_agents() {
            let _ = self.acp.kill(&agent).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_limit_only_the_prompt_error_names_reaches_clients_and_the_supervisor() {
    let Some(host) = host().await else { return };
    host.full_spare();
    let chat = host.open(&[]).await;
    let (soon, later) = (now_secs() + 3600, now_secs() + 3 * 86_400);

    host.run(
        &chat,
        json!({ "error": quota_error(json!({
            "poolId": "plan", "meterId": "seven_day", "resetsAt": iso(later),
            "errorKind": "rate_limit", "rateLimit": rejected("five_hour", soon),
        })) }),
    )
    .await;

    let reached = host.reached();
    assert_eq!(reached.len(), 1, "{reached:?}");
    assert_eq!(reached[0]["resetsAt"], later);
    assert_eq!(reached[0]["kind"], "seven_day");
    assert_eq!(host.scheduled(), vec![later]);
    let order: Vec<String> = host
        .events
        .0
        .lock()
        .iter()
        .map(|(kind, _)| kind.clone())
        .filter(|kind| kind == "acp:usage_update" || kind == "acp:agent_error")
        .collect();
    assert_eq!(order, vec!["acp:usage_update", "acp:agent_error"]);
    host.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_adapters_internal_error_moves_the_chat() {
    let Some(host) = host().await else { return };
    host.limits(
        &host.spare,
        json!({ "five_hour": window(10.0, now_secs() + 600) }),
    );
    let chat = host.open(&[]).await;
    let reset = now_secs() + 3600;

    host.run(
        &chat,
        json!({ "error": { "code": -32603, "message": "Internal error: limit",
            "data": { "errorKind": "rate_limit", "rateLimit": rejected("five_hour", reset) } } }),
    )
    .await;

    assert_eq!(
        host.reached().first().map(|l| l["resetsAt"].clone()),
        Some(json!(reset))
    );
    let actions = host.of("acp:claude_limit_action");
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0]["action"], "switched");
    assert_eq!(actions[0]["to"]["id"], host.spare.as_str());
    host.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_limit_the_usage_update_reported_is_not_sent_again() {
    let Some(host) = host().await else { return };
    host.full_spare();
    let chat = host.open(&[]).await;
    let (soon, later) = (now_secs() + 3600, now_secs() + 3 * 86_400);
    let mut limit = rejected("five_hour", soon);
    limit["unifiedWindows"] = json!({
        "five_hour": { "utilization": 1, "resetsAt": soon, "status": "rejected" },
        "seven_day": { "utilization": 1, "resetsAt": later, "status": "rejected" },
    });
    let error = quota_error(json!({
        "poolId": "plan", "meterId": "seven_day", "resetsAt": iso(later),
        "errorKind": "rate_limit", "rateLimit": limit,
    }));

    host.run(
        &chat,
        json!({ "notify": [usage_update(limit)], "error": error }),
    )
    .await;

    let reached = host.reached();
    assert_eq!(reached.len(), 1, "{reached:?}");
    assert_eq!(reached[0]["resetsAt"], later);
    assert_eq!(host.scheduled(), vec![later]);

    // The next turn's error stands alone again.
    let next = later + 3600;
    host.run(
        &chat,
        json!({ "error": quota_error(json!({
            "errorKind": "rate_limit", "rateLimit": rejected("seven_day", next) })) }),
    )
    .await;
    assert_eq!(host.reached().len(), 2);
    assert_eq!(host.scheduled(), vec![later, next]);
    host.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_error_with_a_later_reset_corrects_the_usage_update() {
    let Some(host) = host().await else { return };
    host.full_spare();
    let chat = host.open(&[]).await;
    let (soon, later) = (now_secs() + 3600, now_secs() + 3 * 86_400);
    let limit = rejected("five_hour", soon);

    host.run(
        &chat,
        json!({ "notify": [usage_update(limit.clone())], "error": quota_error(json!({
            "poolId": "plan", "meterId": "seven_day", "resetsAt": iso(later),
            "errorKind": "rate_limit", "rateLimit": limit })) }),
    )
    .await;

    let resets: Vec<Value> = host
        .reached()
        .iter()
        .map(|l| l["resetsAt"].clone())
        .collect();
    assert_eq!(resets, vec![json!(soon), json!(later)]);
    assert_eq!(host.scheduled(), vec![soon, later]);
    host.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rate_limit_that_does_not_block_is_ignored() {
    let Some(host) = host().await else { return };
    let chat = host.open(&[]).await;
    let reset = now_secs() + 3600;
    let mut overage = rejected("five_hour", reset);
    overage["isUsingOverage"] = json!(true);
    for limit in [
        json!({ "status": "allowed_warning", "resetsAt": reset, "rateLimitType": "five_hour" }),
        overage,
    ] {
        host.run(
            &chat,
            json!({ "error": { "code": -32603, "message": "Internal error: 429",
                "data": { "errorKind": "rate_limit", "rateLimit": limit } } }),
        )
        .await;
    }
    assert_eq!(host.of("acp:agent_error").len(), 2);
    assert!(host.reached().is_empty());
    assert!(host.of("acp:claude_limit_action").is_empty());
    host.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unmanaged_agents_error_is_left_as_it_is() {
    let Some(host) = host().await else { return };
    let mut config = host.config(&[]);
    config.config_id = Some("custom:claude".to_string());
    let chat = host.open_with(config).await;
    host.run(
        &chat,
        json!({ "error": quota_error(json!({
            "errorKind": "rate_limit", "rateLimit": rejected("five_hour", now_secs() + 60) })) }),
    )
    .await;
    assert_eq!(host.of("acp:agent_error").len(), 1);
    assert!(host.reached().is_empty());
    host.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_models_window_does_not_hold_the_chat() {
    let Some(host) = host().await else { return };
    let (soon, later) = (now_secs() + 3600, now_secs() + 3 * 86_400);
    let opus_full = json!({
        "five_hour": window(20.0, soon),
        "model_scoped": [{ "display_name": "Opus", "utilization": 100, "resets_at": iso(later) }],
    });
    host.limits(&host.spare, opus_full.clone());
    host.limits(
        "default",
        json!({ "five_hour": window(100.0, soon), "model_scoped": opus_full["model_scoped"] }),
    );
    let chat = host
        .open(&[("MOCK_MODEL", "sonnet;sonnet,opus".to_string())])
        .await;

    host.run(
        &chat,
        json!({ "error": quota_error(json!({
            "errorKind": "rate_limit", "rateLimit": rejected("five_hour", soon) })) }),
    )
    .await;

    let actions = host.of("acp:claude_limit_action");
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0]["action"], "switched");
    host.stop().await;
}

fn quota(percent: f64, resets_at: i64) -> Value {
    json!({ "method": "quota/status_update", "params": { "pools": [
        { "poolId": "plan", "label": "Plan usage", "state": "available", "meters": [
            { "meterId": "five_hour", "label": "5-hour limit", "usedPercent": percent,
              "window": "PT5H", "resetsAt": iso(resets_at), "status": "ok" } ] },
        { "poolId": "extra_usage", "label": "Extra usage", "state": "unavailable", "meters": [] },
    ] } })
}

fn signed_in() -> Value {
    json!({ "method": "auth/status_update", "params": { "state": "authenticated", "accounts": [
        { "label": "Claude Max", "active": true, "email": "someone@example.com",
          "organization": "Secret Org", "_meta": { "claudeCode": { "kind": "account", "plan": "max" } } } ] } })
}

fn signed_out() -> Value {
    json!({ "method": "auth/status_update", "params": { "state": "unauthenticated" } })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_quota_updates_the_cache_and_auth_loss_drops_it() {
    let Some(host) = host().await else { return };
    let (soon, later) = (now_secs() + 3600, now_secs() + 3 * 86_400);
    host.limits(
        "default",
        json!({ "five_hour": window(10.0, soon), "seven_day": window(30.0, later) }),
    );
    host.usage().await;
    let chat = host.open(&[]).await;

    host.run(
        &chat,
        json!({ "notify": [signed_in(), quota(55.0, soon), quota(55.0, soon)] }),
    )
    .await;

    let pushed = host.of("acp:claude_usage_update");
    assert_eq!(pushed.len(), 1, "{pushed:?}");
    assert_eq!(pushed[0]["usage"]["accountId"], "default");
    assert_eq!(pushed[0]["usage"]["subscriptionType"], "max");
    let cached = host.usage().await;
    let percents: Vec<f64> = cached.windows.iter().map(|w| w.percent).collect();
    assert_eq!(percents, vec![55.0, 30.0], "the weekly window stays");
    assert_eq!(host.probes(), 1);

    host.run(
        &chat,
        json!({ "notify": [
            { "method": "quota/status_update", "params": { "pools": [] } }, signed_out() ] }),
    )
    .await;
    let pushed = host.of("acp:claude_usage_update");
    assert_eq!(pushed.len(), 2, "{pushed:?}");
    assert_eq!(pushed[1], json!({ "invalidated": "default" }));
    assert_eq!(host.usage().await.windows[0].percent, 10.0);
    assert_eq!(host.probes(), 2);

    let all = serde_json::to_string(&*host.events.0.lock()).unwrap();
    assert!(!all.contains("someone@example.com") && !all.contains("Secret Org"));
    host.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_auth_report_from_before_the_spawn_ended_still_counts() {
    let Some(host) = host().await else { return };
    host.limits(
        "default",
        json!({ "five_hour": window(10.0, now_secs() + 3600) }),
    );
    host.usage().await;
    let early = json!([
        { "method": "_auth/status_update", "params": { "authStatus": { "kind": "none", "label": "Not logged in" } } },
        signed_out(),
    ]);
    host.open(&[("MOCK_EARLY", early.to_string())]).await;

    eventually("the invalidated usage", || async {
        (!host.of("acp:claude_usage_update").is_empty()).then_some(())
    })
    .await;
    assert_eq!(
        host.of("acp:claude_usage_update"),
        vec![json!({ "invalidated": "default" })]
    );
    host.stop().await;
}
