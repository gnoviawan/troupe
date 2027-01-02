use agent_client_protocol::v1::schema::TextContent;
use serde_json::json;

use super::*;
use crate::acp::agent_session_import::{import_agent_session, ImportAgentSessionRequest};
use crate::acp::codex_agent::{CodexAgentService, CodexSignInCheck, CODEX_ACP_CONFIG_ID};
use crate::acp::manager::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};
use crate::acp::session_fork::{fork_session, ForkError, ForkRequest};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

pub(super) struct Host {
    pub acp: Arc<AcpManager>,
    pub store: Arc<SessionPersistence>,
    pub relay: Arc<WsRelaySink>,
    pub dir: tempfile::TempDir,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl Host {
    pub async fn new(accounts: bool) -> Self {
        let serial = TIMEOUT_TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("agent.py"), super::mock_agent::MOCK_AGENT).unwrap();
        std::fs::create_dir(dir.path().join("work")).unwrap();
        let store = SessionPersistence::open(dir.path().join("store"))
            .await
            .unwrap();
        let relay = Arc::new(WsRelaySink::with_persistence(256, store.clone()));
        let mut acp = AcpManager::with_persistence(vec![relay.clone()], store.clone());
        if accounts {
            acp.codex_agent = Arc::new(CodexAgentService::with_logins_for_test(dir.path(), &[]));
        }
        Self {
            acp: Arc::new(acp),
            store,
            relay,
            dir,
            _serial: serial,
        }
    }

    pub fn cwd(&self) -> String {
        let cwd = self.dir.path().join("work").canonicalize().unwrap();
        cwd.to_string_lossy().into_owned()
    }

    fn config(&self, mode: &str) -> AgentConfig {
        let path = |p: PathBuf| p.to_string_lossy().into_owned();
        AgentConfig {
            config_id: Some(CODEX_ACP_CONFIG_ID.into()),
            name: "Codex".into(),
            command: find_python().unwrap().into(),
            args: vec![
                "-u".into(),
                path(self.dir.path().join("agent.py")),
                path(self.dir.path().into()),
                mode.into(),
            ],
            env: HashMap::new(),
            allow_terminal: false,
        }
    }

    async fn agent(&self, mode: &str) -> AgentId {
        self.acp.spawn(self.config(mode)).await.unwrap().agent_id
    }

    pub fn sent(&self, method: &str) -> Vec<Value> {
        let log = std::fs::read_to_string(self.dir.path().join("log.jsonl")).unwrap_or_default();
        log.lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|m| m["method"] == method)
            .collect()
    }

    fn seed(&self, id: &str, prompts: &[&str]) {
        let turns: Vec<Value> = prompts.iter().enumerate()
            .map(|(i, p)| json!({ "id": format!("{id}{i}"), "prompt": p, "reply": format!("re: {p}") }))
            .collect();
        std::fs::write(
            self.dir.path().join("threads.json"),
            json!({ id: turns }).to_string(),
        )
        .unwrap();
    }

    fn threads(&self) -> usize {
        let db = std::fs::read_to_string(self.dir.path().join("threads.json")).unwrap();
        serde_json::from_str::<Value>(&db)
            .unwrap()
            .as_object()
            .unwrap()
            .len()
    }

    pub async fn chat(&self, agent: &AgentId) -> SessionId {
        let context = SessionCreationContext {
            project_id: Some("p1".into()),
            ..Default::default()
        };
        self.acp
            .new_session_with_context(agent, self.cwd(), vec![], context)
            .await
            .unwrap()
            .session_id
    }

    pub async fn say(&self, agent: &AgentId, chat: &SessionId, turn: &str, words: &str) {
        let content = vec![ContentBlock::Text(TextContent::new(words))];
        let request = PromptTurnRequest {
            agent_id: agent.clone(),
            session_id: chat.clone(),
            content: content.clone(),
            record_content: content,
            turn_id: Some(turn.into()),
            origin: TurnOrigin::User,
        };
        run_prompt_turn(&self.acp, &self.relay, request)
            .await
            .unwrap();
    }

    pub async fn resume(
        &self,
        agent: &AgentId,
        chat: &SessionId,
    ) -> Result<SessionReopenOutcome, String> {
        self.acp
            .resume_session(agent, chat.clone(), self.cwd(), vec![], None)
            .await
    }

    pub async fn reopen(
        &self,
        agent: &AgentId,
        chat: &SessionId,
    ) -> Result<SessionReopenOutcome, NotReopened> {
        self.acp
            .reopen_or_continue(ReopenCall {
                load: false,
                agent_id: agent.clone(),
                session_id: chat.clone(),
                cwd: self.cwd(),
                additional_directories: vec![],
                mcp_servers: None,
            })
            .await
    }

    pub async fn import(
        &self,
        agent: &AgentId,
        id: &str,
    ) -> crate::acp::session_persistence::SessionMetadata {
        import_agent_session(
            &self.acp,
            &self.store,
            ImportAgentSessionRequest {
                agent_id: agent.clone(),
                session_id: id.into(),
                cwd: self.cwd(),
                title: None,
                updated_at: None,
                project_id: Some("p1".into()),
                worktree_path: None,
                worktree_branch: None,
            },
        )
        .await
        .unwrap()
    }

    pub async fn fork(
        &self,
        chat: &SessionId,
        before: Option<&str>,
    ) -> Result<crate::acp::session_persistence::SessionMetadata, ForkError> {
        self.fork_if(chat, before, Ok(())).await
    }

    async fn fork_if(
        &self,
        chat: &SessionId,
        before: Option<&str>,
        wanted: Result<(), ForkError>,
    ) -> Result<crate::acp::session_persistence::SessionMetadata, ForkError> {
        let request = ForkRequest {
            session_id: chat.0.clone(),
            before_message_id: before.map(str::to_string),
            command_id: None,
        };
        fork_session(&self.acp, &self.store, request, || wanted.clone()).await
    }

    pub async fn prompts(&self, chat: &str) -> Vec<String> {
        self.store
            .replay_after(chat, 0)
            .unwrap()
            .iter()
            .filter(|r| r.type_ == "user_prompt")
            .map(|r| {
                r.payload["content"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    /// The note that went with the last prompt.
    pub fn last_note(&self) -> String {
        let sent = self.sent("session/prompt");
        sent.last().unwrap()["params"]["prompt"][1]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    pub async fn end(self) {
        self.acp.kill_all().await;
    }
}

async fn host() -> Option<Host> {
    if find_python().is_none() {
        assert_eq!(
            std::env::var(SKIP_ENV).as_deref(),
            Ok("1"),
            "these tests need python3"
        );
        return None;
    }
    Some(Host::new(false).await)
}

const FULL: &str = "You are running inside Troupe";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_reads_without_opening() {
    let Some(h) = host().await else { return };
    h.seed("old", &["one", "two"]);
    let agent = h.agent("").await;
    let chat = h.import(&agent, "old").await;
    assert_eq!(chat.status, PersistedSessionStatus::Closed);
    assert_eq!(chat.title.as_deref(), Some("Agent title"));
    assert_eq!(chat.model_id.as_deref(), Some("m1"));
    assert_eq!(h.prompts("old").await, ["one", "two"]);
    assert_eq!(h.sent(READ_METHOD).len(), 1);
    assert!(h.sent("session/load").is_empty() && h.sent("session/close").is_empty());
    let id = SessionId("old".into());
    assert_eq!(h.acp.owns_session(&agent, id.clone()).await, Ok(false));
    h.resume(&agent, &id).await.unwrap();
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_falls_back_to_load_and_close() {
    let Some(h) = host().await else { return };
    h.seed("old", &["one"]);
    let agent = h.agent("old").await;
    h.import(&agent, "old").await;
    assert!(h.sent(READ_METHOD).is_empty());
    assert_eq!(h.sent("session/load").len(), 1);
    assert_eq!(h.sent("session/close").len(), 1);
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_one_shot_sessions_stay_out_of_history() {
    let Some(h) = host().await else { return };
    let agent = h.agent("").await;
    let open = |agent: AgentId, promotable: bool, throwaway: bool| {
        let context = SessionCreationContext {
            ephemeral: true,
            promotable,
            throwaway,
            ..Default::default()
        };
        let (acp, cwd) = (h.acp.clone(), h.cwd());
        async move {
            acp.new_session_with_context(&agent, cwd, vec![], context)
                .await
                .unwrap()
                .session_id
        }
    };
    let flag =
        || h.sent("session/new").last().unwrap()["params"]["_meta"]["codex"]["ephemeral"].clone();
    let once = open(agent.clone(), false, true).await;
    assert_eq!(flag(), json!(true));
    assert!(h.acp.promote_session(&agent, once).await.is_err());
    let warm = open(agent.clone(), true, true).await;
    assert_eq!(flag(), Value::Null);
    h.acp.promote_session(&agent, warm).await.unwrap();
    open(agent.clone(), false, false).await;
    assert_eq!(flag(), Value::Null);
    let old = h.agent("old").await;
    open(old, false, true).await;
    assert_eq!(flag(), Value::Null);

    let session = crate::acp::oneshot::OneShotSession::start(
        &h.acp,
        crate::acp::oneshot::OneShotRequest {
            config: h.config(""),
            cwd: h.cwd(),
            model: None,
            project_id: None,
            tools: Default::default(),
            mcp_servers: vec![],
            forbid_tools: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(flag(), json!(true));
    drop(session);
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_thread_is_retried_and_not_loaded() {
    let Some(h) = host().await else { return };
    let agent = h.agent("").await;
    let chat = h.chat(&agent).await;
    h.say(&agent, &chat, "t1", "hello").await;
    h.acp
        .close_session_keeping_recipe(&agent, chat.clone())
        .await
        .unwrap();
    let busy = h.dir.path().join("busy");

    std::fs::write(&busy, "2").unwrap();
    h.resume(&agent, &chat).await.unwrap();
    assert_eq!(h.sent("session/resume").len(), 3);
    h.acp
        .close_session_keeping_recipe(&agent, chat.clone())
        .await
        .unwrap();

    std::fs::write(&busy, "100").unwrap();
    let recipe = h.acp.launch_recipe(&chat).unwrap();
    let moving = h.acp.begin_host_move(&chat).await;
    let error = crate::acp::limit_runtime::reopen(&h.acp, &moving, &agent, &chat, &recipe, "test")
        .await
        .unwrap_err();
    assert_eq!(error.resume, "ACP_THREAD_ACTIVE_WRITER: in use");
    assert!(!error.session_is_gone() && !error.is_unexplained());
    assert_eq!(h.sent("session/resume").len(), 8);
    assert!(h.sent("session/load").is_empty());
    drop(moving);
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_provider_mismatch_is_tagged_and_a_fork_continues() {
    let Some(h) = host().await else { return };
    h.seed("old", &["one"]);
    let agent = h.agent("mismatch").await;
    h.import(&agent, "old").await;
    let chat = SessionId("old".into());
    let error = h.resume(&agent, &chat).await.unwrap_err();
    assert_eq!(error, "ACP_MODEL_PROVIDER_MISMATCH: other provider");
    let forked = h.fork(&chat, None).await.unwrap();
    assert_eq!(h.prompts(&forked.session_id).await, ["one"]);
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_of_local_commands_goes_on_in_a_fresh_session() {
    let Some(h) = host().await else { return };
    let agent = h.agent("").await;
    let chat = h.chat(&agent).await;
    h.say(&agent, &chat, "t1", "/status").await;
    h.acp.close_session(&agent, chat.clone()).await.unwrap();

    let Err(NotReopened::Continued(next)) = h.reopen(&agent, &chat).await else {
        panic!("not continued")
    };
    assert_eq!(next.config_id, CODEX_ACP_CONFIG_ID);
    let meta = h.store.metadata(&next.session_id).unwrap();
    assert_eq!(meta.continued_from.as_deref(), Some(chat.0.as_str()));
    assert_eq!(meta.project_id.as_deref(), Some("p1"));
    assert_eq!(
        h.store.metadata(&chat.0).unwrap().status,
        PersistedSessionStatus::Closed
    );
    assert!(h.store.session_controls(&next.session_id).await.is_some());
    // Asked again, the same continuation answers.
    let Err(NotReopened::Continued(again)) = h.reopen(&agent, &chat).await else {
        panic!("not continued")
    };
    assert_eq!(again, next);
    assert_eq!(h.sent("session/new").len(), 2);
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_chat_with_a_real_turn_stays_lost() {
    let Some(h) = host().await else { return };
    let agent = h.agent("").await;
    let chat = h.chat(&agent).await;
    h.say(&agent, &chat, "t1", "hello").await;
    h.acp.close_session(&agent, chat.clone()).await.unwrap();
    std::fs::remove_file(h.dir.path().join("threads.json")).unwrap();
    let Err(NotReopened::Failed(error)) = h.reopen(&agent, &chat).await else {
        panic!("continued")
    };
    assert!(error.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX), "{error}");
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_imported_chat_gets_the_whole_contract_once() {
    let Some(h) = host().await else { return };
    h.seed("old", &["one"]);
    let agent = h.agent("").await;
    h.import(&agent, "old").await;
    let chat = SessionId("old".into());
    h.resume(&agent, &chat).await.unwrap();
    h.say(&agent, &chat, "t1", "two").await;
    assert!(h.last_note().contains(FULL), "{}", h.last_note());
    h.acp.close_session(&agent, chat.clone()).await.unwrap();
    h.resume(&agent, &chat).await.unwrap();
    h.say(&agent, &chat, "t2", "three").await;
    assert!(!h.last_note().is_empty() && !h.last_note().contains(FULL));

    let own = h.chat(&agent).await;
    assert!(h.store.contract_delivered(&own.0));
    let context = SessionCreationContext {
        ephemeral: true,
        promotable: true,
        ..Default::default()
    };
    let warm = h
        .acp
        .new_session_with_context(&agent, h.cwd(), vec![], context)
        .await
        .unwrap()
        .session_id;
    h.acp.promote_session(&agent, warm.clone()).await.unwrap();
    assert!(h.store.contract_delivered(&warm.0));
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_open_chat_forks_at_a_turn() {
    let Some(h) = host().await else { return };
    let agent = h.agent("").await;
    assert_eq!(
        h.sent("initialize")[0]["params"]["clientCapabilities"]["session"]["cursors"],
        json!({})
    );
    let caps = json!(h.acp.capabilities(&agent).unwrap());
    assert_eq!(
        caps["_meta"]["troupe/fork"],
        json!({ "supported": true, "atMessage": true })
    );
    let chat = h.chat(&agent).await;
    for (turn, words) in [
        ("t1", "one"),
        ("t2", "two"),
        ("t3", "three"),
        ("t4", "/status"),
    ] {
        h.say(&agent, &chat, turn, words).await;
    }
    let forked = h.fork(&chat, Some("turn:t3")).await.unwrap();
    assert_eq!(h.prompts(&forked.session_id).await, ["one", "two"]);
    assert_eq!(forked.project_id.as_deref(), Some("p1"));
    assert_eq!(forked.cwd, h.cwd());
    assert_eq!(forked.model_id.as_deref(), Some("m1"));
    assert_eq!(forked.status, PersistedSessionStatus::Closed);
    assert_eq!(h.threads(), 2);
    // A private process did the work, and the chat stays open.
    let reads = h.sent(READ_METHOD);
    assert_ne!(reads[0]["pid"], h.sent("session/new")[0]["pid"]);
    assert_eq!(h.acp.owns_session(&agent, chat.clone()).await, Ok(true));

    // Only a local command follows: Codex copies all it stored.
    let most = h.fork(&chat, Some("turn:t4")).await.unwrap();
    assert_eq!(h.prompts(&most.session_id).await.len(), 3);
    assert!(h.sent("session/fork")[1]["params"]["cursorId"].is_null());

    // A closed chat, whose agent is gone, forks through another of its kind.
    h.acp.close_session(&agent, chat.clone()).await.unwrap();
    h.acp.kill(&agent).await.unwrap();
    h.agent("").await;
    let first = h.fork(&chat, Some("turn:t2")).await.unwrap();
    assert_eq!(h.prompts(&first.session_id).await, ["one"]);
    assert!(matches!(
        h.fork(&chat, Some("turn:nope")).await,
        Err(ForkError::NotFound(_))
    ));
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_fork_leaves_nothing() {
    let Some(h) = host().await else { return };
    let agent = h.agent("").await;
    let chat = h.chat(&agent).await;
    h.say(&agent, &chat, "t1", "one").await;
    assert!(matches!(
        h.fork_if(&chat, None, Err(ForkError::Busy("gone"))).await,
        Err(ForkError::Busy("gone"))
    ));
    assert_eq!(h.threads(), 1);
    assert_eq!(h.store.list_sessions().len(), 1);
    let old = h.agent("old").await;
    let other = h.chat(&old).await;
    h.say(&old, &other, "t1", "one").await;
    assert!(matches!(h.fork(&other, None).await, Err(ForkError::Refused(_))));
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fork_keeps_the_account_of_its_source() {
    if find_python().is_none() {
        return;
    }
    let h = Host::new(true).await;
    let accounts = h.acp.codex_agent().clone();
    let work = accounts.add_account("Work").unwrap().id;
    let scope = SpawnScope {
        project_id: Some("p1".into()),
        chat: crate::acp::LaunchChat::New {
            account_id: work.clone(),
        },
    };
    let agent = h
        .acp
        .spawn_with_command_id(h.config(""), None, scope)
        .await
        .unwrap()
        .agent_id;
    let chat = h.chat(&agent).await;
    accounts
        .set_chat_account("p1", &chat.0, Some(&work), None, CodexSignInCheck::Skip)
        .await
        .unwrap();
    h.say(&agent, &chat, "t1", "one").await;
    let forked = h.fork(&chat, None).await.unwrap();
    let snapshot = accounts.accounts_snapshot().await.unwrap();
    assert_eq!(snapshot.chat_profiles.get(&forked.session_id), Some(&work));
    h.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_quick_chat_forks_into_its_folder() {
    let Some(h) = host().await else { return };
    let root = tempfile::tempdir().unwrap();
    let _guard = crate::acp::quick_chat::set_quick_chat_root_for_test(root.path());
    let (folder, dir) = crate::acp::quick_chat::prepare_new_chat_dir().unwrap();
    let agent = h.agent("").await;
    let context = SessionCreationContext {
        quick_chat_id: Some(folder.clone()),
        ..Default::default()
    };
    let cwd = dir.to_string_lossy().into_owned();
    let chat = h
        .acp
        .new_session_with_context(&agent, cwd, vec![], context)
        .await
        .unwrap()
        .session_id;
    h.say(&agent, &chat, "t1", "one").await;
    let forked = h.fork(&chat, None).await.unwrap();
    assert_eq!(forked.quick_chat_id, Some(folder));
    assert_eq!(
        forked.kind,
        crate::acp::session_persistence::SessionKind::Quick
    );
    h.end().await;
}
