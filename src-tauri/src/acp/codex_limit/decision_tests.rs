//! What the supervisor decides for a limit signal, driven through its sink
//! with fake agents and a fixed usage probe.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::super::{CodexLimitHandle, CODEX_CONFIG_ID};
use super::Supervisor;
use crate::acp::claude_limit::schedule::Schedule;
use crate::acp::codex_accounts::usage::ProbeVerdict;
use crate::acp::codex_agent::{
    CodexAgentService, CodexLaunchAuth, CodexSignInCheck, CodexUsageProbe,
};
use crate::acp::config::{AgentConfig, AgentId};
use crate::acp::events::EVENT_AGENT_ERROR;
use crate::acp::manager::AgentLaunch;
use crate::acp::AcpManager;
use crate::web::sink::{AcpEvent, EventSink};
use crate::web::WsRelaySink;

/// The `rateLimits` every Account reports.
struct Probe(Value);

#[async_trait::async_trait]
impl CodexUsageProbe for Probe {
    async fn probe(&self, _codex_home: &Path) -> ProbeVerdict {
        ProbeVerdict::Limits(json!({ "rateLimits": self.0 }))
    }
}

#[derive(Default)]
struct Actions(parking_lot::Mutex<Vec<Value>>);

impl EventSink for Actions {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == "acp:codex_limit_action" {
            self.0.lock().push(event.payload.clone());
        }
    }
}

struct Lab {
    _dir: tempfile::TempDir,
    acp: Arc<AcpManager>,
    handle: CodexLimitHandle,
    supervisor: Supervisor,
    inbox: tokio::sync::mpsc::UnboundedReceiver<super::Input>,
    actions: Arc<Actions>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn iso(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0)
        .unwrap()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn five_hour(percent: u32, resets_at: i64) -> Value {
    json!({ "primary": { "usedPercent": percent, "windowDurationMins": 300, "resetsAt": resets_at } })
}

impl Lab {
    /// Chat `s1` runs on the Default Account, the only one.
    fn start(limits: Value) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut codex = CodexAgentService::with_logins_for_test(dir.path(), &[]);
        codex.set_auto_switch(true).unwrap();
        codex.set_usage_probe_for_test(Arc::new(Probe(limits)));
        let actions = Arc::new(Actions::default());
        let (handle, inbox) = CodexLimitHandle::channel();
        let acp = Arc::new(AcpManager::with_host_agents(
            vec![actions.clone()],
            Arc::new(crate::acp::claude_agent::ClaudeAgentService::without_host_state()),
            Arc::new(codex),
        ));
        let agent = AgentId("agent-1".to_string());
        acp.install_test_agent_with_sessions(agent.clone(), ["s1".to_string()].into());
        // The recipe is for another chat, so every move of `s1` fails at once.
        acp.record_launch_for_test(
            &agent,
            "other",
            AgentLaunch {
                config: AgentConfig {
                    config_id: Some(CODEX_CONFIG_ID.to_string()),
                    name: "agent".to_string(),
                    command: "node".to_string(),
                    args: Vec::new(),
                    env: HashMap::new(),
                    allow_terminal: false,
                },
                project_id: Some("proj-1".to_string()),
                claude: crate::acp::claude_agent::ClaudeLaunchAuth::Unmanaged,
                codex: CodexLaunchAuth::Account("default".to_string()),
                antigravity: crate::acp::antigravity_agent::AntigravityLaunchAuth::Unmanaged,
            },
        );
        let supervisor = Supervisor::new(
            acp.clone(),
            Arc::new(WsRelaySink::new()),
            Schedule::open(None, "codex-limit"),
            Duration::ZERO,
            inbox.clock,
            inbox.limited,
        );
        Self {
            _dir: dir,
            acp,
            handle,
            supervisor,
            inbox: inbox.rx,
            actions,
        }
    }

    /// Report a limit and return the actions it caused.
    async fn limit(&mut self, data: Value) -> Vec<Value> {
        self.actions.0.lock().clear();
        self.handle.sink().emit(&AcpEvent {
            sid: Some("s1".to_string()),
            type_: EVENT_AGENT_ERROR,
            payload: json!({ "agentId": "agent-1", "sessionId": "s1", "data": data }),
        });
        while let Ok(input) = self.inbox.try_recv() {
            tokio::time::timeout(Duration::from_secs(20), self.supervisor.handle(input))
                .await
                .expect("the supervisor handles the limit");
        }
        self.actions.0.lock().clone()
    }

    /// The reset the one scheduled resume waits for, and its window.
    fn scheduled(&mut self) -> Option<(i64, Option<String>)> {
        self.supervisor
            .schedule
            .remove("s1")
            .map(|entry| (entry.at, entry.window))
    }
}

fn exhausted() -> Value {
    json!({ "errorKind": "quota_exhausted" })
}

#[tokio::test]
async fn the_reset_of_the_error_wins_over_the_usage_read() {
    let (read, said) = (now() + 3600, now() + 7200);
    let mut lab = Lab::start(five_hour(100, read));
    lab.limit(json!({
        "errorKind": "quota_exhausted",
        "poolId": "codex",
        "meterId": "primary",
        "resetsAt": iso(said),
    }))
    .await;
    assert_eq!(lab.scheduled(), Some((said, Some("session".to_string()))));
}

#[tokio::test]
async fn a_read_with_no_full_window_falls_back_to_the_fullest() {
    let reset = now() + 3600;
    let mut limits = five_hour(40, reset);
    limits["secondary"] =
        json!({ "usedPercent": 98, "windowDurationMins": 10_080, "resetsAt": reset + 86_400 });
    let mut lab = Lab::start(limits);
    lab.limit(exhausted()).await;
    assert_eq!(
        lab.scheduled(),
        Some((reset + 86_400, Some("weekly".to_string())))
    );
}

#[tokio::test]
async fn a_rate_limit_counts_only_when_usage_confirms_it() {
    let reset = now() + 3600;
    let rate = json!({ "message": "Codex turn failed.", "codexErrorInfo": "rateLimitExceeded" });
    let mut lab = Lab::start(five_hour(60, reset));
    assert_eq!(lab.limit(rate.clone()).await, Vec::<Value>::new());
    assert!(lab.handle.limited_until().is_empty());

    let mut lab = Lab::start(five_hour(100, reset));
    lab.limit(rate).await;
    assert_eq!(lab.scheduled(), Some((reset, Some("session".to_string()))));
}

#[tokio::test]
async fn an_ignored_limit_does_not_block_a_later_one() {
    let reset = now() + 3600;
    let mut lab = Lab::start(five_hour(100, reset));
    lab.acp.codex_agent().set_auto_switch(false).unwrap();
    let signal = json!({ "errorKind": "quota_exhausted", "resetsAt": iso(reset) });
    assert_eq!(lab.limit(signal.clone()).await, Vec::<Value>::new());
    lab.acp.codex_agent().set_auto_switch(true).unwrap();
    lab.limit(signal.clone()).await;
    assert_eq!(lab.scheduled().map(|(at, _)| at), Some(reset));
    // The same limit again, after it was acted on, is not acted on twice.
    assert_eq!(lab.limit(signal).await, Vec::<Value>::new());
}

#[tokio::test]
async fn an_ignored_limit_without_a_reset_does_not_block_a_later_one() {
    let mut lab = Lab::start(json!({ "primary": { "usedPercent": 100 } }));
    lab.acp.codex_agent().set_auto_switch(false).unwrap();
    assert_eq!(lab.limit(exhausted()).await, Vec::<Value>::new());
    // The chat now belongs to another Account, so the next limit restarts it.
    let codex = lab.acp.codex_agent();
    let other = codex.insert_profile("Other").unwrap().id;
    codex
        .set_chat_account("proj-1", "s1", Some(&other), None, CodexSignInCheck::Skip)
        .await
        .unwrap();
    let actions = lab.limit(exhausted()).await;
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0]["action"], "failed");
}

#[tokio::test]
async fn a_failed_move_can_be_tried_again() {
    let reset = now() + 3600;
    let mut lab = Lab::start(five_hour(100, reset));
    let codex = lab.acp.codex_agent();
    let other = codex.insert_profile("Other").unwrap().id;
    codex
        .set_chat_account("proj-1", "s1", Some(&other), None, CodexSignInCheck::Skip)
        .await
        .unwrap();
    let signal = json!({ "errorKind": "quota_exhausted", "resetsAt": iso(reset) });
    let first = lab.limit(signal.clone()).await;
    assert_eq!(first[0]["action"], "failed", "{first:?}");
    let second = lab.limit(signal).await;
    assert_eq!(second.len(), 1, "{second:?}");
    assert_eq!(second[0]["action"], "failed");
}
