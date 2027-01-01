use serde_json::{json, Value};

use super::engine::{
    GroupPost, LookRule, Looker, MemberChats, Notes, RoutinePost, RoutinePostError, RoutineTurn,
    TurnStarted,
};
use super::graph::apply_ops;
use super::initiative::{
    Day, Hire, Hours, KeptIdea, Level, PlanReading, SettingsChange, StartOutcome,
};
use super::model::{
    Automation, AutomationId, Graph, NodeId, Op, Run, RunId, RunStatus, RunTrigger, Schedule,
    Trigger,
};
use super::routines::RoutineDraft;
use super::scope::Missed;
use crate::acp::config::AgentConfig;
use crate::crew::model::MemberId;

/// Chat history with no prompts.
pub fn no_history() -> std::sync::Arc<dyn super::suggest::PromptHistory> {
    std::sync::Arc::new(|_: &str, _: i64| Vec::new())
}

/// Fri 2026-10-30 08:00 UTC, the day after [`weekday_asks`].
pub const FRIDAY_MS: i64 = 1_793_347_200_000;

/// `p1` asked "summarize the <n> open PRs in termul" at 09:05 UTC on Mon
/// 2026-10-26 .. Thu 2026-10-29; other projects asked nothing.
pub fn weekday_asks(project_id: &str) -> Vec<super::suggest::Prompt> {
    if project_id != "p1" {
        return Vec::new();
    }
    [
        1_793_005_500_000,
        1_793_091_900_000,
        1_793_178_300_000,
        1_793_264_700_000,
    ]
    .into_iter()
    .enumerate()
    .map(|(n, at_ms)| super::suggest::Prompt {
        at_ms,
        text: format!("summarize the {n} open PRs in termul"),
    })
    .collect()
}

pub fn node_id(id: &str) -> NodeId {
    NodeId::parse(id).unwrap()
}

pub fn ops(value: Value) -> Vec<Op> {
    serde_json::from_value(value).unwrap()
}

pub fn apply(a: &Automation, value: Value) -> Automation {
    apply_ops(a, &ops(value)).unwrap()
}

/// A weekday-morning automation that passes every rule: fetch with a key,
/// have an agent extract, branch, shape, and post.
pub fn sample_automation() -> Automation {
    let graph: Graph = serde_json::from_value(json!({
        "nodes": [
            { "id": "fetch", "label": "Fetch items", "spec": {
                "kind": "http", "method": "GET",
                "url": "https://api.example.com/items?since={{trigger.scheduled_for}}",
                "headers": [{ "name": "Authorization", "value": "Bearer {{secrets.API_KEY}}" }],
                "body": null,
                "allowed_hosts": ["api.example.com"] } },
            { "id": "extract", "label": "Extract", "spec": {
                "kind": "agent", "agent_id": "claude", "model": "sonnet",
                "prompt": "Summarize {{nodes.fetch.output.items}}",
                "output_schema": { "type": "object",
                    "properties": { "summary": { "type": "string" }, "urgent": { "type": "boolean" } },
                    "required": ["summary", "urgent"] },
                "timeout_ms": 120000, "max_attempts": 2, "tools": ["search", "read", "search"] } },
            { "id": "check", "label": "Urgent?", "spec": {
                "kind": "condition", "left": "{{nodes.extract.output.urgent}}", "op": "eq", "right": "true" } },
            { "id": "shape", "label": "Shape", "spec": {
                "kind": "transform", "fields": [{ "name": "text", "value": "{{nodes.extract.output.summary}}" }] } },
            { "id": "post", "label": "Notify", "spec": {
                "kind": "http", "method": "POST", "url": "https://hooks.example.com/notify",
                "headers": [{ "name": "X-Key", "value": "{{secrets.HOOK_KEY}}" }],
                "body": "{{nodes.shape.output}}",
                "allowed_hosts": ["hooks.example.com"] } },
            { "id": "alert", "label": "Fetch failed", "spec": { "kind": "fail", "message": "fetch failed" } }
        ],
        "edges": [
            { "from": "trigger", "port": "out", "to": "fetch" },
            { "from": "fetch", "port": "out", "to": "extract" },
            { "from": "fetch", "port": "error", "to": "alert" },
            { "from": "extract", "port": "out", "to": "check" },
            { "from": "check", "port": "true", "to": "shape" },
            { "from": "shape", "port": "out", "to": "post" }
        ]
    }))
    .unwrap();
    let mut a = Automation::new("project-1".into(), "Morning digest".into(), 1_000);
    a.id = AutomationId::from("auto-1".to_string());
    a.graph = graph;
    a.trigger = serde_json::from_value::<Trigger>(json!({
        "kind": "schedule",
        "schedule": { "kind": "cron", "expr": "0 5 * * 1-5", "timezone": "America/New_York" }
    }))
    .unwrap();
    a
}

/// An installed service for one test, seen only on the test's own thread, so
/// tests that expect none are left alone. Use a current-thread runtime.
pub(crate) mod test_install {
    use std::cell::RefCell;
    use std::sync::Arc;

    use crate::automation::service::AutomationService;

    thread_local! {
        static CURRENT: RefCell<Option<Arc<AutomationService>>> = const { RefCell::new(None) };
    }

    pub(crate) fn current() -> Option<Arc<AutomationService>> {
        CURRENT.with(|current| current.borrow().clone())
    }

    /// Uninstalls when dropped.
    pub(crate) struct Installed;

    impl Drop for Installed {
        fn drop(&mut self) {
            CURRENT.with(|current| current.borrow_mut().take());
        }
    }

    pub(crate) fn install(service: Arc<AutomationService>) -> Installed {
        CURRENT.with(|current| *current.borrow_mut() = Some(service));
        Installed
    }
}

/// What stands in for the groups of a host.
pub type InGroups = Box<
    dyn Fn(
            GroupPost,
            RoutinePost,
            TurnStarted,
            tokio_util::sync::CancellationToken,
        ) -> futures::future::BoxFuture<'static, Result<RoutineTurn, RoutinePostError>>
        + Send
        + Sync,
>;

/// Home chats that answer every post with `reply`, or hold it until its run
/// is cancelled when there is none. Turns run in `chat-ana`.
pub struct FakeChats {
    /// Where each post for a group went, next to its place in `posts`.
    pub to_groups: parking_lot::Mutex<Vec<GroupPost>>,
    /// Gets what is for a group in place of `posts`, when a test has one.
    pub in_groups: parking_lot::Mutex<Option<InGroups>>,
    pub home: Option<std::path::PathBuf>,
    pub reply: parking_lot::Mutex<Option<Result<RoutineTurn, RoutinePostError>>>,
    /// `(member id, post)` in order.
    pub posts: parking_lot::Mutex<Vec<(String, RoutinePost)>>,
    /// When every member was hired; `None` when nobody is on the crew.
    pub hired_at: parking_lot::Mutex<Option<i64>>,
    /// What looks think with, notes and plan included.
    pub agent: parking_lot::Mutex<Option<AgentConfig>>,
    pub notes: parking_lot::Mutex<Notes>,
    pub plan: parking_lot::Mutex<Option<PlanReading>>,
    pub plan_reads: std::sync::atomic::AtomicUsize,
    /// What the home chat says about the turn of an unfinished start.
    pub turn: parking_lot::Mutex<StartOutcome>,
    /// The rules every member has.
    pub rules: parking_lot::Mutex<Vec<LookRule>>,
    /// The ideas members got to start by themselves, one entry a look.
    pub acts: std::sync::Arc<parking_lot::Mutex<Vec<Vec<KeptIdea>>>>,
}

impl FakeChats {
    pub fn answering(reply: Option<Result<RoutineTurn, RoutinePostError>>) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            to_groups: parking_lot::Mutex::default(),
            in_groups: parking_lot::Mutex::default(),
            home: Some(std::env::temp_dir()),
            reply: parking_lot::Mutex::new(reply),
            posts: parking_lot::Mutex::default(),
            hired_at: parking_lot::Mutex::new(Some(0)),
            agent: parking_lot::Mutex::default(),
            notes: parking_lot::Mutex::default(),
            plan: parking_lot::Mutex::default(),
            plan_reads: std::sync::atomic::AtomicUsize::new(0),
            turn: parking_lot::Mutex::new(StartOutcome::NotSent),
            rules: parking_lot::Mutex::default(),
            acts: std::sync::Arc::default(),
        })
    }

    /// Every turn ends at once in `chat-ana`.
    pub fn delivering() -> std::sync::Arc<Self> {
        Self::answering(Some(Ok(RoutineTurn {
            chat_id: "chat-ana".to_string(),
            summary: Some("Sent the digest.".to_string()),
        })))
    }
}

impl MemberChats for FakeChats {
    fn home(&self, _: &MemberId) -> Option<std::path::PathBuf> {
        self.home.clone()
    }

    fn crew_folder(&self) -> Option<std::path::PathBuf> {
        self.home.clone()
    }

    /// As [`Self::post`], under the id of the group.
    fn post_in_group(
        &self,
        to: GroupPost,
        post: RoutinePost,
        started: TurnStarted,
        cancel: tokio_util::sync::CancellationToken,
    ) -> futures::future::BoxFuture<'_, Result<RoutineTurn, RoutinePostError>> {
        if let Some(in_groups) = &*self.in_groups.lock() {
            return in_groups(to, post, started, cancel);
        }
        let group = MemberId::parse(&to.group_id).unwrap();
        self.to_groups.lock().push(to);
        self.post(&group, post, started, cancel)
    }

    fn paused(&self, _: &MemberId) -> bool {
        matches!(&*self.reply.lock(), Some(Err(RoutinePostError::Paused)))
    }

    fn looker(&self, member: &MemberId) -> Option<Looker> {
        Some(Looker {
            hire: Hire {
                member: member.clone(),
                at: (*self.hired_at.lock())?,
            },
            name: "Ana".to_string(),
            agent_id: "mock".to_string(),
        })
    }

    fn notes(&self, _: &MemberId) -> Notes {
        self.notes.lock().clone()
    }

    fn agent(&self, _: &str) -> Option<AgentConfig> {
        self.agent.lock().clone()
    }

    fn plan_used<'a>(
        &'a self,
        _: &'a AgentConfig,
    ) -> futures::future::BoxFuture<'a, Option<PlanReading>> {
        self.plan_reads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let used = *self.plan.lock();
        Box::pin(async move { used })
    }

    fn find_turn(&self, _: &Hire, _: String) -> futures::future::BoxFuture<'static, StartOutcome> {
        let turn = self.turn.lock().clone();
        Box::pin(async move { turn })
    }

    fn rules(&self, _: &Hire) -> Vec<LookRule> {
        self.rules.lock().clone()
    }

    fn act(&self, _: Hire, ideas: Vec<KeptIdea>) -> futures::future::BoxFuture<'static, ()> {
        let acts = std::sync::Arc::clone(&self.acts);
        Box::pin(async move { acts.lock().push(ideas) })
    }

    fn post(
        &self,
        member: &MemberId,
        post: RoutinePost,
        started: TurnStarted,
        cancel: tokio_util::sync::CancellationToken,
    ) -> futures::future::BoxFuture<'_, Result<RoutineTurn, RoutinePostError>> {
        let reply = self.reply.lock().clone();
        // Every other error means that no turn ran.
        let ran = match &reply {
            None | Some(Ok(_)) => true,
            Some(Err(error)) => matches!(
                error,
                RoutinePostError::TimedOut
                    | RoutinePostError::Cancelled
                    | RoutinePostError::Unavailable("turn_failed")
            ),
        };
        if ran {
            started("chat-ana");
        }
        self.posts.lock().push((member.to_string(), post));
        Box::pin(async move {
            match reply {
                Some(reply) => reply,
                None => {
                    cancel.cancelled().await;
                    Err(RoutinePostError::Cancelled)
                }
            }
        })
    }
}

/// Settings that let a member look around at any hour.
pub fn suggesting() -> SettingsChange {
    SettingsChange {
        level: Some(Level::Suggest),
        hours: Some(any_time()),
        ..SettingsChange::default()
    }
}

/// Every minute of every day in UTC but the last one.
pub fn any_time() -> Hours {
    Hours {
        days: vec![
            Day::Mon,
            Day::Tue,
            Day::Wed,
            Day::Thu,
            Day::Fri,
            Day::Sat,
            Day::Sun,
        ],
        from: "00:00".to_string(),
        to: "23:59".to_string(),
        timezone: "UTC".to_string(),
    }
}

/// A run of the look `look` that began at `now`.
pub fn look_run(look: &Automation, now: i64) -> Run {
    Run {
        id: RunId::generate(),
        automation_id: look.id.clone(),
        revision: look.revision,
        graph: look.graph.clone(),
        trigger: RunTrigger::Event,
        scheduled_for: now,
        status: RunStatus::Running,
        started_at: now,
        finished_at: None,
        stop_reason: None,
        summary: None,
        conversation_id: None,
        worktree_id: None,
        parked: None,
        event: None,
    }
}

/// The run `id` once it is no longer running.
pub async fn run_settled(store: &super::store::AutomationStore, id: &RunId) -> Run {
    for _ in 0..1_500 {
        let run = store.get_run(id).unwrap().unwrap();
        if run.status != RunStatus::Running {
            return run;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("run {id} never settled");
}

/// A draft that runs every hour.
pub fn hourly(name: &str, message: &str) -> RoutineDraft {
    RoutineDraft {
        name: name.to_string(),
        message: message.to_string(),
        when: Schedule::Every {
            every_ms: 3_600_000,
            anchor_ms: 0,
        }
        .into(),
        missed: Missed::RunOnce,
        answers: None,
    }
}

pub use engine_support::*;

mod engine_support {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::Arc;

    use parking_lot::Mutex;

    use crate::acp::AcpManager;
    use crate::automation::agents::AgentRegistry;
    use crate::automation::engine::{Clock, Engine, EngineDeps, HttpConfig, MemberChats};
    use crate::automation::mcp::{McpClient, ProjectMcpServers};
    use crate::automation::page::Door;
    use crate::automation::secrets::{SecretError, SecretVault, Secrets};
    use crate::automation::store::AutomationStore;

    #[derive(Default)]
    pub struct FakeClock(AtomicI64);

    impl FakeClock {
        pub fn at(ms: i64) -> Arc<Self> {
            Arc::new(Self(AtomicI64::new(ms)))
        }

        pub fn set(&self, ms: i64) {
            self.0.store(ms, Ordering::SeqCst);
        }
    }

    impl Clock for FakeClock {
        fn now_ms(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    /// A keychain in a map; `unavailable` makes every call fail like a
    /// locked keychain.
    #[derive(Default)]
    pub struct MemoryVault {
        pub entries: Mutex<HashMap<String, String>>,
        pub unavailable: bool,
    }

    impl SecretVault for MemoryVault {
        fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
            if self.unavailable {
                return Err(SecretError::KeychainUnavailable);
            }
            Ok(self.entries.lock().get(account).cloned())
        }

        fn set(&self, account: &str, value: &str) -> Result<(), SecretError> {
            if self.unavailable {
                return Err(SecretError::KeychainUnavailable);
            }
            self.entries
                .lock()
                .insert(account.to_string(), value.to_string());
            Ok(())
        }

        fn delete(&self, account: &str) -> Result<(), SecretError> {
            if self.unavailable {
                return Err(SecretError::KeychainUnavailable);
            }
            self.entries.lock().remove(account);
            Ok(())
        }
    }

    pub struct TestEngine {
        pub engine: Arc<Engine>,
        pub clock: Arc<FakeClock>,
        pub store: Arc<AutomationStore>,
        pub agents: Arc<AgentRegistry>,
        pub secrets: Arc<Secrets>,
    }

    /// An engine on an in-memory store whose every project resolves to
    /// `root`, with no MCP servers.
    pub fn test_engine(root: PathBuf, vault: Arc<dyn SecretVault>, http: HttpConfig) -> TestEngine {
        let none: ProjectMcpServers = Arc::new(|_| Vec::new());
        let client = crate::automation::mcp::test_support::FakeMcp::new();
        test_engine_with_mcp(root, vault, http, none, client)
    }

    pub fn test_engine_with_mcp(
        root: PathBuf,
        vault: Arc<dyn SecretVault>,
        http: HttpConfig,
        mcp_servers: ProjectMcpServers,
        mcp_client: Arc<dyn McpClient>,
    ) -> TestEngine {
        let store = Arc::new(AutomationStore::open_in_memory().unwrap());
        build(
            store,
            root,
            vault,
            http,
            (mcp_servers, mcp_client),
            None,
            Door::shut(),
        )
    }

    /// [`test_engine`] over `store`, so a second engine can stand in for a
    /// restarted host on the same database file.
    pub fn test_engine_on(
        store: Arc<AutomationStore>,
        root: PathBuf,
        vault: Arc<dyn SecretVault>,
        http: HttpConfig,
    ) -> TestEngine {
        let none: ProjectMcpServers = Arc::new(|_| Vec::new());
        let client = crate::automation::mcp::test_support::FakeMcp::new();
        build(store, root, vault, http, (none, client), None, Door::shut())
    }

    /// An engine on an in-memory store that posts routines to `chats`, with
    /// no secrets and no project.
    pub fn test_engine_with_chats(chats: Option<Arc<dyn MemberChats>>) -> TestEngine {
        let none: ProjectMcpServers = Arc::new(|_| Vec::new());
        build(
            Arc::new(AutomationStore::open_in_memory().unwrap()),
            std::env::temp_dir(),
            Arc::new(MemoryVault::default()),
            HttpConfig::default(),
            (none, crate::automation::mcp::test_support::FakeMcp::new()),
            chats,
            Door::shut(),
        )
    }

    /// An engine on `store` whose members have `servers`, reached through
    /// `client`, and chat in `chats`.
    pub fn test_engine_with_apps(
        store: Arc<AutomationStore>,
        chats: Arc<dyn MemberChats>,
        servers: ProjectMcpServers,
        client: Arc<dyn McpClient>,
    ) -> TestEngine {
        build(
            store,
            std::env::temp_dir(),
            Arc::new(MemoryVault::default()),
            HttpConfig::default(),
            (servers, client),
            Some(chats),
            Door::shut(),
        )
    }

    /// An engine on `store` whose members have no apps and chat in `chats`, and
    /// whose routines reach pages through `pages`.
    pub fn test_engine_with_pages(
        store: Arc<AutomationStore>,
        chats: Arc<dyn MemberChats>,
        pages: Door,
    ) -> TestEngine {
        let none: ProjectMcpServers = Arc::new(|_| Vec::new());
        build(
            store,
            std::env::temp_dir(),
            Arc::new(MemoryVault::default()),
            HttpConfig::default(),
            (none, crate::automation::mcp::test_support::FakeMcp::new()),
            Some(chats),
            pages,
        )
    }

    fn build(
        store: Arc<AutomationStore>,
        root: PathBuf,
        vault: Arc<dyn SecretVault>,
        http: HttpConfig,
        (mcp_servers, mcp_client): (ProjectMcpServers, Arc<dyn McpClient>),
        member_chats: Option<Arc<dyn MemberChats>>,
        pages: Door,
    ) -> TestEngine {
        let clock = FakeClock::at(1_000);
        let agents = Arc::new(AgentRegistry::in_memory());
        let secrets = Arc::new(Secrets::new(vault, store.clone()));
        let engine = Engine::new(EngineDeps {
            store: store.clone(),
            agents: agents.clone(),
            secrets: secrets.clone(),
            acp: Arc::new(AcpManager::new(vec![])),
            project_roots: Arc::new(move |_| Some(root.clone())),
            clock: clock.clone(),
            http,
            mcp_servers,
            mcp_client,
            member_chats,
            pages,
        })
        .unwrap();
        TestEngine {
            engine,
            clock,
            store,
            agents,
            secrets,
        }
    }
}
