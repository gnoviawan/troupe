//! What `on_limit` does with the turns that start during its check, with a
//! switch that failed, and with several exhausted windows.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use super::super::{ClaudeLimitHandle, CLAUDE_CONFIG_ID};
use super::{Input, Schedule, Supervisor};
use crate::acp::claude_accounts::usage::ClaudeRateLimit;
use crate::acp::claude_accounts::ClaudeAccountStore;
use crate::acp::claude_agent::{ClaudeAgentService, ClaudeLaunchAuth, ClaudeUsageProbe};
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::manager::AgentLaunch;
use crate::acp::AcpManager;
use crate::web::sink::{AcpEvent, EventSink};
use crate::web::WsRelaySink;

type Hook = Box<dyn Fn() + Send + Sync>;

/// The `rate_limits` of each account dir name, and what runs once during the
/// next probe.
#[derive(Default)]
struct Probe {
    limits: parking_lot::Mutex<HashMap<String, Value>>,
    during: parking_lot::Mutex<Option<Hook>>,
}

#[async_trait::async_trait]
impl ClaudeUsageProbe for Probe {
    async fn probe(&self, config_dir: Option<&Path>) -> Result<String, String> {
        let hook = self.during.lock().take();
        if let Some(hook) = hook {
            hook();
        }
        let key = config_dir
            .and_then(|dir| dir.file_name()?.to_str())
            .unwrap_or("default");
        let limits = self.limits.lock().get(key).cloned().unwrap_or(json!({}));
        Ok(json!({
            "subscription_type": "max",
            "rate_limits_available": true,
            "rate_limits": limits,
        })
        .to_string())
    }
}

#[derive(Default)]
struct Recorded(parking_lot::Mutex<Vec<Value>>);

impl EventSink for Recorded {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == "acp:claude_limit_action" {
            self.0.lock().push(event.payload.clone());
        }
    }
}

struct Host {
    dir: tempfile::TempDir,
    probe: Arc<Probe>,
    actions: Arc<Recorded>,
    handle: ClaudeLimitHandle,
    inbox: tokio::sync::mpsc::UnboundedReceiver<Input>,
    supervisor: Supervisor,
    spare: String,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn window(percent: f64, resets_at: i64) -> Value {
    json!({
        "utilization": percent,
        "resets_at": chrono::DateTime::from_timestamp(resets_at, 0).unwrap().to_rfc3339(),
    })
}

fn rejected(kind: &str, resets_at: Option<i64>) -> ClaudeRateLimit {
    ClaudeRateLimit {
        status: "rejected".to_string(),
        resets_at,
        kind: Some(kind.to_string()),
        percent: None,
        overage_in_use: false,
    }
}

fn agent() -> AgentId {
    AgentId("agent-1".to_string())
}

fn chat() -> SessionId {
    SessionId("s1".to_string())
}

/// A chat on the built-in account, with one more account, `spare`.
fn host() -> Host {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = ClaudeAgentService::with_logins_for_test(dir.path(), &[]);
    let spare = claude.insert_profile("Spare").unwrap().id;
    claude.set_auto_switch(true).unwrap();
    let probe = Arc::new(Probe::default());
    claude.set_usage_probe_for_test(probe.clone());
    let actions = Arc::new(Recorded::default());
    let relay = Arc::new(WsRelaySink::new());
    let (handle, inbox) = ClaudeLimitHandle::channel();
    let acp = Arc::new(AcpManager::with_claude_agent(
        vec![relay.clone(), actions.clone()],
        Arc::new(claude),
    ));
    acp.set_claude_limit(handle.clone());
    acp.install_test_agent_with_sessions(agent(), ["s1".to_string()].into());
    acp.record_launch_for_test(
        &agent(),
        "s1",
        AgentLaunch {
            config: AgentConfig {
                config_id: Some(CLAUDE_CONFIG_ID.to_string()),
                name: "agent".to_string(),
                command: "node".to_string(),
                args: Vec::new(),
                env: HashMap::new(),
                allow_terminal: false,
            },
            project_id: Some("proj-1".to_string()),
            claude: ClaudeLaunchAuth::Account("default".to_string()),
            codex: crate::acp::codex_agent::CodexLaunchAuth::Unmanaged,
            antigravity: crate::acp::antigravity_agent::AntigravityLaunchAuth::Unmanaged,
        },
    );
    let supervisor = Supervisor::new(
        acp,
        relay,
        Schedule::load(None),
        Duration::ZERO,
        inbox.clock,
        inbox.limited,
    );
    Host {
        dir,
        probe,
        actions,
        handle,
        inbox: inbox.rx,
        supervisor,
        spare,
    }
}

impl Host {
    fn limits(&self, account: &str, limits: Value) {
        self.probe.limits.lock().insert(account.to_string(), limits);
    }

    fn full_spare(&self) {
        self.limits(
            &self.spare,
            json!({ "five_hour": window(100.0, now() + 600) }),
        );
    }

    async fn limit(&mut self, limit: ClaudeRateLimit) {
        self.supervisor.on_limit(agent(), chat(), limit).await;
    }

    async fn turn(&mut self) {
        self.handle.turn_started(chat());
        self.drain().await;
    }

    async fn drain(&mut self) {
        while let Ok(input) = self.inbox.try_recv() {
            self.supervisor.handle(input).await;
        }
    }

    fn actions(&self) -> Vec<String> {
        self.actions
            .0
            .lock()
            .iter()
            .map(|action| action["action"].as_str().unwrap().to_string())
            .collect()
    }

    fn limited_until(&self) -> Option<SystemTime> {
        self.handle.limited_until().get("default").copied()
    }
}

fn at(secs: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(u64::try_from(secs).unwrap())
}

#[tokio::test]
async fn a_turn_that_starts_during_the_check_is_left_alone() {
    let mut host = host();
    host.full_spare();
    let reset = now() + 3600;
    host.turn().await;
    let handle = host.handle.clone();
    *host.probe.during.lock() = Some(Box::new(move || handle.turn_started(chat())));

    host.limit(rejected("five_hour", Some(reset))).await;

    assert_eq!(host.actions(), Vec::<String>::new());
    assert_eq!(host.supervisor.schedule.next_at(), None);
    assert_eq!(
        host.limited_until(),
        Some(at(reset)),
        "the account stays limited"
    );

    // The newer turn reaches the same limit and is handled.
    host.drain().await;
    host.limit(rejected("five_hour", Some(reset))).await;
    assert_eq!(host.actions(), vec!["resume_scheduled"]);
}

#[tokio::test]
async fn a_failed_switch_can_be_tried_again() {
    let mut host = host();
    host.limits(
        &host.spare,
        json!({ "five_hour": window(10.0, now() + 600) }),
    );
    let reset = now() + 3600;
    let store = ClaudeAccountStore::new(host.dir.path(), host.dir.path().join("shared"));
    let spare = host.spare.clone();
    *host.probe.during.lock() = Some(Box::new(move || {
        store.remove(&spare).unwrap();
    }));
    host.turn().await;

    host.limit(rejected("five_hour", Some(reset))).await;
    assert_eq!(host.actions(), vec!["failed"]);

    host.turn().await;
    host.limit(rejected("five_hour", Some(reset))).await;
    assert_eq!(host.actions(), vec!["failed", "resume_scheduled"]);
}

#[tokio::test]
async fn the_chat_waits_for_the_latest_exhausted_window() {
    let mut host = host();
    host.full_spare();
    let (soon, later) = (now() + 3600, now() + 3 * 86_400);
    host.limits(
        "default",
        json!({ "five_hour": window(100.0, soon), "seven_day": window(100.0, later) }),
    );

    host.limit(rejected("five_hour", Some(soon))).await;

    assert_eq!(host.supervisor.schedule.next_at(), Some(later));
    assert_eq!(host.limited_until(), Some(at(later)));
}

#[tokio::test]
async fn a_limit_without_a_reset_waits_for_the_latest_exhausted_window() {
    let mut host = host();
    host.full_spare();
    let (soon, later) = (now() + 3600, now() + 3 * 86_400);
    host.limits(
        "default",
        json!({ "five_hour": window(100.0, soon), "seven_day": window(100.0, later) }),
    );

    host.limit(rejected("five_hour", None)).await;

    assert_eq!(host.supervisor.schedule.next_at(), Some(later));
}

#[tokio::test]
async fn a_later_reset_of_the_same_turn_moves_the_resume_once() {
    let mut host = host();
    host.full_spare();
    let (soon, later) = (now() + 3600, now() + 3 * 86_400);
    host.turn().await;

    host.limit(rejected("five_hour", Some(soon))).await;
    host.limit(rejected("seven_day", Some(later))).await;
    host.limit(rejected("five_hour", Some(soon + 60))).await;

    assert_eq!(host.supervisor.schedule.next_at(), Some(later));
    assert_eq!(host.limited_until(), Some(at(later)));
    assert_eq!(host.actions(), vec!["resume_scheduled", "resume_scheduled"]);
}

#[tokio::test]
async fn a_second_report_of_an_ignored_limit_in_the_same_turn_changes_nothing() {
    let mut host = host();
    host.supervisor
        .acp
        .claude_agent()
        .set_auto_switch(false)
        .unwrap();
    let (soon, later) = (now() + 3600, now() + 3 * 86_400);
    host.turn().await;
    host.limit(rejected("five_hour", Some(soon))).await;
    // A client moved the chat meanwhile: a fresh decision would restart it.
    host.supervisor
        .acp
        .claude_agent()
        .set_chat_account(
            "proj-1",
            "s1",
            Some(&host.spare),
            None,
            crate::acp::SignInCheck::Skip,
        )
        .await
        .unwrap();

    host.limit(rejected("seven_day", Some(later))).await;

    assert_eq!(host.actions(), Vec::<String>::new());
    assert_eq!(host.limited_until(), Some(at(later)));
}
