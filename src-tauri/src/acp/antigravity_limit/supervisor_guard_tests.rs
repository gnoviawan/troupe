//! The supervisor's handling of repeated limits, model groups and loops,
//! driven one input at a time.

use std::collections::HashMap;

use serde_json::Value;

use super::*;
use crate::acp::antigravity_agent::AntigravityAgentService;
use crate::acp::antigravity_limit::{AntigravityLimitHandle, AntigravityLimitInbox};
use crate::acp::config::AgentConfig;
use crate::acp::manager::{AgentLaunch, FakeTurn};
use crate::web::sink::{AcpEvent, EventSink};

const PROJECT: &str = "proj-1";
const HOUR_MS: i64 = 3_600_000;

#[derive(Default)]
struct Recorded(parking_lot::Mutex<Vec<Value>>);

impl EventSink for Recorded {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == EVENT_ANTIGRAVITY_LIMIT_ACTION {
            self.0.lock().push(event.payload.clone());
        }
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    supervisor: Supervisor,
    handle: AntigravityLimitHandle,
    inbox: AntigravityLimitInbox,
    actions: Arc<Recorded>,
    agent: AgentId,
    chat: SessionId,
    work: String,
}

/// One chat on the account "Work", the only signed-in one. Every turn fails,
/// so no successful turn resets the supervisor's memory.
async fn rig(auto_switch: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let service = AntigravityAgentService::with_logins_for_test(dir.path(), &["default"]);
    let work = service.insert_profile("Work").unwrap().id;
    service.set_auto_switch(auto_switch).unwrap();
    service
        .set_project_account(PROJECT, Some(&work), None, AntigravitySignInCheck::Skip)
        .await
        .unwrap();
    let actions = Arc::new(Recorded::default());
    let relay = Arc::new(WsRelaySink::new());
    let (handle, inbox) = AntigravityLimitHandle::channel();
    let acp = Arc::new(
        AcpManager::new(vec![relay.clone(), handle.sink(), actions.clone()])
            .with_antigravity_agent(Arc::new(service)),
    );
    acp.set_antigravity_limit(handle.clone());
    let agent = AgentId("agent-1".to_string());
    let chat = SessionId("s1".to_string());
    acp.install_test_agent_with_turns(
        agent.clone(),
        [chat.0.clone()].into(),
        (0..10)
            .map(|_| FakeTurn::Fail("limit".to_string()))
            .collect(),
        false,
    );
    acp.record_launch_for_test(
        &agent,
        &chat.0,
        AgentLaunch {
            config: AgentConfig {
                config_id: Some(ANTIGRAVITY_CONFIG_ID.to_string()),
                name: "agent".to_string(),
                command: "node".to_string(),
                args: Vec::new(),
                env: HashMap::new(),
                allow_terminal: false,
            },
            project_id: Some(PROJECT.to_string()),
            claude: crate::acp::claude_agent::ClaudeLaunchAuth::Unmanaged,
            codex: crate::acp::codex_agent::CodexLaunchAuth::Unmanaged,
            antigravity: AntigravityLaunchAuth::Account(work.clone()),
        },
    );
    let supervisor = Supervisor::new(
        acp,
        relay,
        Schedule::open(None, "antigravity-limit"),
        Duration::ZERO,
        inbox.clock.clone(),
        inbox.limited.clone(),
    );
    Rig {
        _dir: dir,
        supervisor,
        handle,
        inbox,
        actions,
        agent,
        chat,
        work,
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Rig {
    async fn limit(&mut self, resets_at: Option<i64>, group: Option<ModelGroup>) {
        self.drain().await;
        let undecided = self.handle.deciding.begin(&self.chat.0);
        self.supervisor
            .handle(Input::Limit {
                agent_id: self.agent.clone(),
                session_id: self.chat.clone(),
                kind: "quota_exhausted".to_string(),
                resets_at,
                group,
                undecided,
            })
            .await;
    }

    async fn drain(&mut self) {
        while let Ok(input) = self.inbox.rx.try_recv() {
            self.supervisor.handle(input).await;
        }
    }

    fn names(&self) -> Vec<String> {
        self.actions
            .0
            .lock()
            .iter()
            .map(|action| action["action"].as_str().unwrap().to_string())
            .collect()
    }

    /// Run the scheduled resume now.
    async fn resume_now(&mut self) {
        let entry = self.supervisor.schedule.remove(&self.chat.0).unwrap();
        self.supervisor.resume(entry).await;
        while self
            .supervisor
            .acp
            .is_turn_active(&self.agent, self.chat.clone())
            .await
            .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        self.drain().await;
    }
}

#[tokio::test]
async fn a_repeated_limit_still_marks_the_account() {
    let mut rig = rig(false).await;
    rig.limit(None, None).await;
    assert!(rig.handle.limited_until().contains_key(&rig.work));
    rig.handle.forget_limits(&rig.work);
    assert!(rig.handle.limited_until().is_empty());
    rig.limit(None, None).await;
    assert!(rig.handle.limited_until().contains_key(&rig.work));
}

#[tokio::test]
async fn a_repeat_is_skipped_until_a_turn_succeeds() {
    let mut rig = rig(true).await;
    let reset = Some(now_ms() + HOUR_MS);
    rig.limit(reset, None).await;
    rig.limit(reset, None).await;
    assert_eq!(rig.names(), ["resume_scheduled"]);
    rig.supervisor
        .handle(Input::TurnSucceeded {
            session_id: rig.chat.clone(),
        })
        .await;
    rig.limit(reset, None).await;
    assert_eq!(rig.names(), ["resume_scheduled", "resume_scheduled"]);
}

#[tokio::test]
async fn a_limit_is_kept_for_its_model_group() {
    let mut rig = rig(false).await;
    let reset = now_ms() + HOUR_MS;
    rig.limit(Some(reset), Some(ModelGroup::Gemini)).await;
    let until = epoch(reset / 1000);
    assert_eq!(
        rig.handle.limited_for(Some(ModelGroup::Gemini)),
        HashMap::from([(rig.work.clone(), until)])
    );
    assert!(rig
        .handle
        .limited_for(Some(ModelGroup::ThirdParty))
        .is_empty());
    assert_eq!(rig.handle.limited_until().get(&rig.work), Some(&until));
}

#[tokio::test]
async fn a_past_reset_schedules_nothing_and_a_near_one_waits() {
    let mut rig = rig(true).await;
    rig.limit(Some(now_ms() - HOUR_MS), None).await;
    assert!(rig.names().is_empty());
    assert!(
        rig.handle.limited_until().contains_key(&rig.work),
        "an unknown reset still limits the account"
    );

    let before = epoch_secs(SystemTime::now());
    rig.limit(Some(now_ms() + 5_000), None).await;
    let wait = i64::try_from(MIN_AUTO_WAIT.as_secs()).unwrap();
    assert!(rig.supervisor.schedule.next_at().unwrap() >= before + wait);
}

#[tokio::test]
async fn automatic_continuations_stop_after_a_few_in_a_row() {
    let mut rig = rig(true).await;
    let reset = Some(now_ms() + HOUR_MS);
    let mut expected = Vec::new();
    for _ in 0..MAX_AUTO_CONTINUATIONS {
        rig.limit(reset, None).await;
        rig.resume_now().await;
        expected.extend(["resume_scheduled", "resumed"]);
    }
    rig.limit(reset, None).await;
    expected.push("failed");
    assert_eq!(rig.names(), expected);
    assert_eq!(rig.supervisor.schedule.next_at(), None);
    let reason = rig.actions.0.lock().last().unwrap()["reason"].clone();
    assert!(
        reason
            .as_str()
            .unwrap()
            .contains("Send a message to continue"),
        "{reason}"
    );

    // The user's next turn starts over.
    rig.handle.turn_started(rig.chat.clone());
    rig.limit(Some(now_ms() + 2 * HOUR_MS), None).await;
    assert_eq!(rig.names().last().unwrap(), "resume_scheduled");
}

#[tokio::test]
async fn a_failed_move_restores_only_its_own_choice() {
    let rig = rig(true).await;
    let service = rig.supervisor.acp.antigravity_agent().clone();
    let spare = service.insert_profile("Spare").unwrap().id;
    let choose = |id: Option<String>| {
        let (service, chat) = (service.clone(), rig.chat.0.clone());
        async move {
            service
                .set_chat_account(
                    PROJECT,
                    &chat,
                    id.as_deref(),
                    None,
                    AntigravitySignInCheck::Skip,
                )
                .await
                .unwrap();
        }
    };
    let chosen = || {
        let (service, chat) = (service.clone(), rig.chat.0.clone());
        async move {
            let snapshot = service.profile_list().await.unwrap();
            snapshot.chat_profiles.get(&chat).cloned()
        }
    };

    choose(Some(spare.clone())).await;
    rig.supervisor
        .restore_choice(&rig.chat, PROJECT, None, &spare)
        .await;
    assert_eq!(chosen().await, None);

    choose(Some(spare.clone())).await;
    rig.supervisor
        .restore_choice(&rig.chat, PROJECT, Some(&rig.work), &spare)
        .await;
    assert_eq!(chosen().await, Some(rig.work.clone()));

    choose(Some("default".to_string())).await;
    rig.supervisor
        .restore_choice(&rig.chat, PROJECT, Some(&rig.work), &spare)
        .await;
    assert_eq!(chosen().await, Some("default".to_string()));
}

#[tokio::test]
async fn the_account_is_marked_before_the_accounts_are_read() {
    let mut rig = rig(false).await;
    let launch = rig.supervisor.acp.agent_launch(&rig.agent).unwrap();
    // Without host state the account read fails.
    let acp = Arc::new(
        AcpManager::new(Vec::new())
            .with_antigravity_agent(Arc::new(AntigravityAgentService::without_host_state())),
    );
    acp.install_test_agent_with_sessions(rig.agent.clone(), [rig.chat.0.clone()].into());
    acp.record_launch_for_test(&rig.agent, &rig.chat.0, launch);
    assert!(acp.antigravity_agent().profile_list().await.is_err());
    rig.supervisor.acp = acp;
    rig.limit(None, None).await;
    assert!(rig.handle.limited_until().contains_key(&rig.work));
}
