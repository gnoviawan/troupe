#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The chat of a member is opened, resumed and loaded without Claude's own
//! timers, and that of one that asks with rules that make Claude ask, whatever
//! its settings files allow. A scripted agent writes down the requests it gets.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};
use serde_json::{json, Value};

use super::asking::opening_ask_rules;
use super::cannot_ask::CannotAskWhy;
use super::chat::open_member_chat;
use super::model::{CrewMember, CrewState};
use super::place::Place;
use super::rooms::store::{RoomStore, DB_FILE_NAME};
use super::rooms::{test_install, RoomsEngine, RoomsSink};
use super::store::CrewStore;
use super::{installed_for_test, test_member};
use crate::acp::chat_turn::{live_owner, owner_for_send};
use crate::acp::claude_limit::real_loop_tests::Host;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::limit_runtime::{relaunch, Relaunch};
use crate::acp::manager::{
    AskRules, BackgroundWork, ChildOrigin, ConfigOptionValue, NoAskRules, SessionCreationContext,
};
use crate::acp::orchestrator::SubagentApprovals::{self, AllowAll, Ask};
use crate::acp::session_persistence::PersistedSessionStatus;
use crate::acp::work_turn::WorkTurn;
use crate::automation::agents::{AgentRegistry, FILE_NAME};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnError, PromptTurnRequest, TurnOrigin};

pub(super) const MODES: &str = "default;default,acceptEdits,bypassPermissions";
const PINNED: &str = include_str!("../acp/manager/ask_rules_options.json");

/// The options of a chat with the pinned settings `name`, or of one without.
fn options(name: &str) -> Value {
    let pinned: Value = serde_json::from_str(PINNED).unwrap();
    let mut options = json!({ "thinking": { "type": "adaptive", "display": "summarized" } });
    if let Some(settings) = pinned[name].get("settings") {
        options["settings"] = settings.clone();
    }
    options
}

pub(super) struct Crew {
    pub(super) host: Host,
    store: Arc<CrewStore>,
    pub(super) log: PathBuf,
}

impl Crew {
    pub(super) async fn start() -> Option<Self> {
        let host = Host::start(&[("default", 10.0)], "default").await?;
        Some(Self::on(host))
    }

    pub(super) fn on(host: Host) -> Self {
        let log = host.state().join("requests.jsonl");
        Self {
            host,
            store: installed_for_test(),
            log,
        }
    }

    pub(super) fn set(&self, id: &str, edit: impl FnOnce(&mut CrewMember)) {
        let stored = self.store.state().member(id).cloned();
        let mut member = stored.unwrap_or_else(|| test_member(id));
        edit(&mut member);
        self.store.upsert_member(member, None).unwrap();
    }

    pub(super) async fn hire(
        &self,
        id: &str,
        env: &[(&str, &str)],
        edit: impl FnOnce(&mut CrewMember),
    ) -> SessionId {
        self.set(id, edit);
        let log = self.log.to_string_lossy().to_string();
        let mut vars = vec![
            ("MOCK_SESSION_IDS", "unique"),
            ("MOCK_MODES", MODES),
            ("MOCK_REQUEST_LOG", log.as_str()),
        ];
        vars.extend(env);
        let config = self.host.mock_agent_config(&vars);
        let resolve = move |_: &str| Some(config.clone());
        let chat = open_member_chat(&self.host.acp, &self.store, id, &resolve).await;
        let chat = SessionId(chat.expect("the member chat opens"));
        // What a real spawn saves. The host forgets the launch of a chat some
        // time after its agent is gone, and a reopen then reads this.
        let recipe = self.host.acp.launch_recipe(&chat).unwrap();
        AgentRegistry::open(self.host.state().join(FILE_NAME)).record(&recipe.launch.config);
        chat
    }

    /// The groups, without which every chat counts as one of unknown work.
    pub(super) fn install_rooms(&self) -> test_install::Installed {
        test_install::install(RoomsEngine::new(
            RoomStore::open(&self.host.state().join(DB_FILE_NAME)).unwrap(),
            Arc::clone(&self.store),
            Arc::clone(&self.host.acp),
            Arc::clone(&self.host.relay),
            RoomsSink::new(),
            Box::new(|_| None),
        ))
    }

    pub(super) async fn agent(&self, chat: &SessionId) -> AgentId {
        let owner = live_owner(&self.host.acp, chat).await;
        owner.expect("a live agent")
    }

    pub(super) async fn turn(&self, chat: &SessionId, text: &str) -> Result<(), PromptTurnError> {
        self.turn_as(chat, text, "client-turn").await
    }

    /// A turn of a group. Without the groups the host cannot tell whether that
    /// one asks, so it does.
    async fn group_turn(&self, chat: &SessionId, text: &str) -> Result<(), PromptTurnError> {
        self.turn_as(chat, text, "crew").await
    }

    async fn turn_as(
        &self,
        chat: &SessionId,
        text: &str,
        kind: &str,
    ) -> Result<(), PromptTurnError> {
        let agent = owner_for_send(&self.host.acp, chat).await.unwrap();
        self.turn_on(agent, chat, text, kind).await
    }

    pub(super) async fn turn_on(
        &self,
        agent: AgentId,
        chat: &SessionId,
        text: &str,
        kind: &str,
    ) -> Result<(), PromptTurnError> {
        let turn_id = format!("{kind}-{}", uuid::Uuid::new_v4());
        self.run_turn(agent, chat, text, turn_id, TurnOrigin::User)
            .await
    }

    /// The turn of an idea the member starts by itself.
    async fn turn_alone(&self, chat: &SessionId, text: &str) -> Result<(), PromptTurnError> {
        let agent = owner_for_send(&self.host.acp, chat).await.unwrap();
        let turn_id = format!("idea-{}-self", uuid::Uuid::new_v4());
        self.run_turn(agent, chat, text, turn_id, TurnOrigin::Host)
            .await
    }

    async fn run_turn(
        &self,
        agent: AgentId,
        chat: &SessionId,
        text: &str,
        turn_id: String,
        origin: TurnOrigin,
    ) -> Result<(), PromptTurnError> {
        let content = vec![ContentBlock::Text(TextContent::new(text))];
        let request = PromptTurnRequest {
            agent_id: agent,
            session_id: chat.clone(),
            content: content.clone(),
            record_content: content,
            turn_id: Some(turn_id),
            origin,
        };
        let ran = run_prompt_turn(&self.host.acp, &self.host.relay, request).await;
        ran.map(|_| ())
    }

    /// The session of a sub-agent `chat` starts with `subagent_start`.
    async fn start_sub_agent(&self, chat: &SessionId) {
        let origin = ChildOrigin {
            root_session_id: chat.0.clone(),
            parent_session_id: chat.0.clone(),
            parent_dispatch_id: None,
            dispatch_id: "termul-subagent:helper".to_string(),
            depth: 1,
            auto_approve: false,
            work: WorkTurn::default(),
        };
        let context = SessionCreationContext {
            ephemeral: true,
            child_origin: Some(origin),
            ..SessionCreationContext::default()
        };
        let agent = self.agent(chat).await;
        let home = self.host.state().to_string_lossy().into_owned();
        let acp = &self.host.acp;
        let started = acp.new_session_with_context(&agent, home, vec![], context);
        started.await.expect("the sub-agent starts");
    }

    /// Someone picks `mode` in the chat.
    async fn pick_mode(&self, chat: &SessionId, mode: &str) {
        let agent = self.agent(chat).await;
        let set = self.host.acp.set_mode(&agent, chat.clone(), mode.into());
        set.await.unwrap();
    }

    /// Someone picks a value of the option `id` in the chat.
    pub(super) async fn pick_option(&self, chat: &SessionId, id: &str, value: &str) {
        let agent = self.agent(chat).await;
        let value = ConfigOptionValue::Text(value.into());
        let acp = &self.host.acp;
        let set = acp.set_config_option(&agent, chat.clone(), id.into(), value);
        set.await.unwrap();
    }

    /// Wait until the agent of `chat` is seen to work outside a turn, or no
    /// longer to do so with no command running.
    async fn until_it_works(&self, chat: &SessionId, works: bool) {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let agents = self.host.acp.list_agent_summaries_with_ownership().await;
            let working = agents.iter().any(|agent| {
                let commands = json!(agent.background_commands.sessions.get(&chat.0));
                let mut commands = commands.as_array().into_iter().flatten();
                agent.working_sessions.contains(&chat.0)
                    || commands.any(|command| command["state"] == "running")
            });
            if working == works {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "works is not {works}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    fn hooks_still_off(&self, id: &str) -> bool {
        let view = self.store.view().asks;
        view.hooks_still_off.iter().any(|member| member == id)
    }

    pub(super) async fn why_not(&self, chat: &SessionId) -> CannotAskWhy {
        match self.turn(chat, "mode").await {
            Err(PromptTurnError::CannotAsk(refusal)) => refusal.why,
            other => panic!("the turn was not refused: {other:?}"),
        }
    }

    pub(super) async fn move_account(&self, chat: &SessionId) {
        let old = self.agent(chat).await;
        let moving = self.host.acp.begin_host_move(chat).await;
        let moved = relaunch(&self.host.acp, &moving, chat, Some(&old), "claude-limit").await;
        assert!(matches!(moved, Ok(Relaunch::Done(new)) if new != old));
    }

    pub(super) fn requests(&self) -> Vec<(String, Value)> {
        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        let lines = log.lines().map(|line| {
            let mut request: Value = serde_json::from_str(line).unwrap();
            let method = request["method"].as_str().unwrap().to_string();
            (method, request["params"].take())
        });
        lines.collect()
    }

    /// Every request that opened a session so far, with its options.
    pub(super) fn opened(&self) -> Vec<(String, Value)> {
        let requests = self.requests().into_iter();
        requests
            .filter(|(method, _)| !method.starts_with("session/set_") && method != "session/close")
            .map(|(method, params)| (method, params["_meta"]["claudeCode"]["options"].clone()))
            .collect()
    }

    /// Every mode and option that was set so far.
    pub(super) fn sets(&self) -> Vec<String> {
        let requests = self.requests().into_iter();
        let set = requests.filter_map(|(method, params)| match method.as_str() {
            "session/set_mode" => Some(params["modeId"].as_str()?.to_string()),
            "session/set_config_option" => {
                let (id, value) = (params["configId"].as_str()?, params["value"].as_str()?);
                Some(format!("{id}={value}"))
            }
            _ => None,
        });
        set.collect()
    }

    /// A turn that needs `rules` is stopped while the agent reopens the chat for
    /// it. The agent goes on with that.
    pub(super) async fn stop_while_reopening(&self, chat: &SessionId, rules: AskRules) {
        let agent = self.agent(chat).await;
        let acp = &self.host.acp;
        let before = self.opened().len();
        let had = acp.ask_rules_of(&agent, chat).await.unwrap();
        let agent_reopens = soon(async || self.opened().len() > before);
        tokio::select! {
            held = acp.hold_ask_rules(&agent, chat, rules) => {
                panic!("the reopen was not stopped: {held:?}")
            }
            () = agent_reopens => {}
        }
        assert_ne!(acp.ask_rules_of(&agent, chat).await.unwrap(), had);
    }

    pub(super) async fn until_it_has(&self, chat: &SessionId, rules: AskRules) {
        let agent = self.agent(chat).await;
        let acp = &self.host.acp;
        soon(async || acp.ask_rules_of(&agent, chat).await.unwrap() == Some(rules)).await;
    }

    pub(super) async fn stop_agents(&self) {
        for agent in self.host.acp.list_agents() {
            let _ = self.host.acp.kill(&agent).await;
        }
    }
}

/// Wait until `is_so`, at most ten seconds.
pub(super) async fn soon(is_so: impl AsyncFn() -> bool) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    while !is_so().await {
        assert!(tokio::time::Instant::now() < deadline, "it takes too long");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

pub(super) fn request(kind: &str, rules: &str) -> (String, Value) {
    (format!("session/{kind}"), options(rules))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_chat_is_created_resumed_and_loaded_with_the_same_rules() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    // The agent refuses to resume, so the host loads the chat instead.
    let env = [("MOCK_RESUME_OK", "0"), ("MOCK_LOAD_OK", "1")];
    let chat = crew.hire("rules-same", &env, |_| {}).await;
    crew.turn(&chat, "mode").await.unwrap();
    crew.move_account(&chat).await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [
            request("new", "all"),
            request("resume", "all"),
            request("load", "all")
        ]
    );
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_that_need_not_ask_only_loses_the_timers() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    let member = crew.hire("rules-none", &[], just_does_it).await;
    crew.turn(&member, "mode").await.unwrap();
    crew.move_account(&member).await;
    crew.turn(&member, "mode").await.unwrap();
    crew.start_sub_agent(&member).await;

    let log = crew.log.to_string_lossy().to_string();
    let env = [("MOCK_REQUEST_LOG", log.as_str())];
    let ordinary = crew.host.open_chat_with(&env).await.session_id;
    crew.move_account(&ordinary).await;
    assert_eq!(
        crew.opened(),
        [
            request("new", "noTimers"),
            request("resume", "noTimers"),
            request("new", "noTimers"),
            request("new", "none"),
            request("resume", "none"),
        ]
    );
    crew.stop_agents().await;
}

/// An agent that starts a resumed session with the user's own mode and options
/// again, as Claude does.
const RESETS: [(&str, &str); 3] = [
    (
        "MOCK_MODES",
        "bypassPermissions;default,acceptEdits,bypassPermissions",
    ),
    ("MOCK_AUTO_APPROVE", "true"),
    ("MOCK_RESUME_RESETS", "1"),
];

pub(super) fn just_does_it(member: &mut CrewMember) {
    member.approvals = AllowAll;
}

/// Claude reads the rules when a session starts, so the open one is replaced
/// before the first turn that has to ask, and before the next one that need
/// not: the user's hooks run again there. The agent, the mode and the options
/// stay.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_gets_a_new_session_when_what_it_has_to_ask_about_changes() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "rules-change";
    let chat = crew.hire(id, &RESETS, just_does_it).await;
    crew.turn(&chat, "mode").await.unwrap();
    crew.pick_mode(&chat, "default").await;
    crew.pick_option(&chat, "auto_approve", "false").await;
    let agent = crew.agent(&chat).await;
    assert_eq!(crew.opened(), [request("new", "noTimers")]);

    crew.set(id, |member| member.approvals = Ask);
    for _ in 0..2 {
        crew.turn(&chat, "mode").await.unwrap();
    }
    crew.set(id, just_does_it);
    for _ in 0..2 {
        crew.turn(&chat, "mode").await.unwrap();
    }
    assert_eq!(
        crew.opened(),
        [
            request("new", "noTimers"),
            request("resume", "all"),
            request("resume", "noTimers"),
        ]
    );
    let picked = ["default", "auto_approve=false"];
    let asks = ["auto_approve=false", "default", "default"];
    let own = ["auto_approve=false", "default"];
    assert_eq!(crew.sets(), [&picked[..], &asks, &own].concat());
    assert_eq!(crew.agent(&chat).await, agent);
    assert!(!crew.hooks_still_off(id));
    crew.stop_agents().await;
}

/// A turn of a group takes the hooks of a member on "Just do it" for that turn
/// only. When something it left running blocks the way back, the own turn runs
/// and the view says so.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_takes_the_hooks_of_a_member_only_for_its_own_turns() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "rules-group";
    let chat = crew.hire(id, &[], just_does_it).await;
    crew.group_turn(&chat, "mode").await.unwrap();
    crew.turn(&chat, "mode").await.unwrap();
    crew.group_turn(&chat, "leave-open").await.unwrap();
    assert!(!crew.hooks_still_off(id));
    let mut opened = vec![
        request("new", "noTimers"),
        request("resume", "all"),
        request("resume", "noTimers"),
        request("resume", "all"),
    ];
    assert_eq!(crew.opened(), opened);

    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(crew.opened(), opened);
    assert!(crew.hooks_still_off(id));
    let view = json!(crew.store.view().asks);
    let off = view["hooksStillOff"].as_array().unwrap();
    assert!(off.contains(&json!(id)));

    // An agent that starts anew runs nothing any more.
    crew.stop_agents().await;
    crew.group_turn(&chat, "mode").await.unwrap();
    crew.turn(&chat, "mode").await.unwrap();
    opened = crew.opened();
    assert_eq!(opened.last(), Some(&request("resume", "noTimers")));
    assert!(!crew.hooks_still_off(id));
    crew.stop_agents().await;
}

/// Nobody asked for that work, so Claude's settings allow nothing in it. Claude
/// is only known to ask by its own word, which is enough.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_a_member_begins_alone_runs_with_the_rules_that_make_claude_ask() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let chat = crew.hire("rules-alone", &[], just_does_it).await;
    crew.turn_alone(&chat, "mode").await.unwrap();
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [
            request("new", "noTimers"),
            request("resume", "all"),
            request("resume", "noTimers")
        ]
    );
    crew.stop_agents().await;
}

/// A command that ended stays in the list of the chat until its next turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_finished_command_does_not_keep_a_chat_from_asking() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "rules-finished";
    let chat = crew.hire(id, &[], just_does_it).await;
    crew.turn(&chat, "background").await.unwrap();
    crew.until_it_works(&chat, false).await;
    let agents = crew.host.acp.list_agent_summaries_with_ownership().await;
    let listed = |agent: &crate::acp::AgentSummary| {
        let commands = agent.background_commands.sessions.get(&chat.0);
        commands.is_some_and(|commands| json!(commands)[0]["state"] == "ended")
    };
    assert!(agents.iter().any(listed), "the command is listed");

    crew.set(id, |member| member.approvals = Ask);
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [request("new", "noTimers"), request("resume", "all")]
    );
    crew.stop_agents().await;
}

/// After a failed reopen nobody knows what the session has, so the next turn
/// reopens it whatever it needs, and with what the user picked since.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_reopen_is_tried_again_with_what_the_user_picked_since() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "rules-again";
    let fails = crew.host.state().join("resume-fails");
    let path = fails.to_string_lossy().to_string();
    let mut env = RESETS.to_vec();
    env.push(("MOCK_RESUME_FAIL", path.as_str()));
    let chat = crew.hire(id, &env, just_does_it).await;
    crew.turn(&chat, "mode").await.unwrap();

    std::fs::write(&fails, "").unwrap();
    crew.set(id, |member| member.approvals = Ask);
    assert_eq!(crew.why_not(&chat).await, CannotAskWhy::NotReopened);
    crew.pick_option(&chat, "auto_approve", "false").await;
    std::fs::remove_file(&fails).unwrap();
    crew.turn(&chat, "mode").await.unwrap();
    let picked = ["auto_approve=false"];
    let restored = ["auto_approve=false", "default"];
    assert_eq!(crew.sets(), [&picked[..], &restored].concat());

    crew.set(id, just_does_it);
    crew.turn(&chat, "mode").await.unwrap();
    std::fs::write(&fails, "").unwrap();
    crew.set(id, |member| member.approvals = Ask);
    assert_eq!(crew.why_not(&chat).await, CannotAskWhy::NotReopened);
    // On "Just do it" the turn runs all the same.
    crew.set(id, just_does_it);
    crew.turn(&chat, "mode").await.unwrap();
    assert!(crew.hooks_still_off(id));
    std::fs::remove_file(&fails).unwrap();
    crew.turn(&chat, "mode").await.unwrap();
    assert!(!crew.hooks_still_off(id));
    assert_eq!(
        crew.opened(),
        [
            request("new", "noTimers"),
            request("resume", "all"),
            request("resume", "all"),
            request("resume", "noTimers"),
            request("resume", "all"),
            request("resume", "noTimers"),
            request("resume", "noTimers"),
        ]
    );
    crew.stop_agents().await;
}

/// The agent goes on with a reopen when the turn that wanted it is stopped, so
/// the next turn cannot rely on the rules from before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_stopped_during_a_reopen_leaves_no_old_rules() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let slow = [("MOCK_RESUME_DELAY", "1")];
    let chat = crew.hire("rules-stopped", &slow, |_| {}).await;
    crew.stop_while_reopening(&chat, AskRules::NoTimers).await;
    crew.until_it_has(&chat, AskRules::NoTimers).await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [
            request("new", "all"),
            request("resume", "noTimers"),
            request("resume", "all"),
        ]
    );
    crew.stop_agents().await;
}

/// The reopen of a stopped turn may end after that of the turn that asks, and
/// then the chat has the looser rules.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_does_not_start_before_an_older_reopen_is_over() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let late = [("MOCK_RESUME_LATE", "1")];
    let chat = crew.hire("rules-late", &late, |_| {}).await;
    crew.stop_while_reopening(&chat, AskRules::NoTimers).await;
    assert_eq!(crew.why_not(&chat).await, CannotAskWhy::Reopening);

    crew.until_it_has(&chat, AskRules::NoTimers).await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [
            request("new", "all"),
            request("resume", "noTimers"),
            request("resume", "all"),
            request("resume", "all"),
        ]
    );
    crew.stop_agents().await;
}

/// Close `chat` while `reopens` waits for its agent, which answers the close
/// first and the reopen after it. It may have the chat again then, so it is
/// asked to close it once more.
async fn close_during<T>(
    crew: &Crew,
    agent: &AgentId,
    chat: &SessionId,
    reopens: impl Future<Output = T>,
) -> T {
    let acp = &crew.host.acp;
    let closed = || {
        let requests = crew.requests().into_iter();
        let closes = requests.filter(|(method, _)| method == "session/close");
        closes.filter(|(_, of)| of["sessionId"] == *chat.0).count()
    };
    let (opened, closed_before) = (crew.opened().len(), closed());
    let closes = async {
        soon(async || crew.opened().len() > opened).await;
        acp.close_session(agent, chat.clone()).await.unwrap();
        assert_eq!(acp.owns_session(agent, chat.clone()).await, Ok(false));
        // The mock answers the late reopen once it has answered another one.
        let other = SessionId("another-chat".to_string());
        let opens = acp.resume_session(agent, other, crew.host.cwd(), Vec::new(), None);
        opens.await.unwrap();
    };
    let (reopened, ()) = tokio::join!(reopens, closes);
    assert_eq!(closed() - closed_before, 2);
    assert_eq!(acp.owns_session(agent, chat.clone()).await, Ok(false));
    reopened
}

/// The host's own reopen of a chat the agent has.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_closed_during_a_reopen_stays_closed() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let late = [("MOCK_RESUME_LATE", "1")];
    let chat = crew.hire("rules-closed", &late, |_| {}).await;
    let agent = crew.agent(&chat).await;
    let acp = &crew.host.acp;
    let reopens = acp.hold_ask_rules(&agent, &chat, AskRules::NoTimers);
    let held = close_during(&crew, &agent, &chat, reopens).await;
    assert_eq!(held, Err(NoAskRules::Reopening));
    crew.stop_agents().await;
}

/// The same when the user opens the chat and the agent has to load it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_closed_during_its_load_stays_closed() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let late = [("MOCK_LOAD_LATE", "1")];
    let chat = crew.hire("rules-closed-load", &late, |_| {}).await;
    let agent = crew.agent(&chat).await;
    let acp = &crew.host.acp;
    acp.close_session(&agent, chat.clone()).await.unwrap();
    let loads = acp.load_session(&agent, chat.clone(), crew.host.cwd(), Vec::new(), None);
    let loaded = close_during(&crew, &agent, &chat, loads).await;
    assert!(loaded.unwrap_err().starts_with("ACP_SESSION_CLOSING"));
    let saved = crew.host.persistence.metadata(&chat.0).unwrap();
    assert_eq!(saved.status, PersistedSessionStatus::Closed);
    crew.stop_agents().await;
}

/// The reopen of a stopped turn leaves the chat in the agent's own mode. The
/// next turn sets the one it had, also when it cannot reopen the chat itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mode_lost_by_a_stopped_turn_comes_back_without_a_reopen() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "rules-stopped-mode";
    let fails = crew.host.state().join("resume-fails");
    let path = fails.to_string_lossy().to_string();
    let mut env = RESETS.to_vec();
    env.extend([
        ("MOCK_RESUME_DELAY", "1"),
        ("MOCK_RESUME_FAIL", path.as_str()),
    ]);
    let chat = crew.hire(id, &env, just_does_it).await;
    crew.turn(&chat, "mode").await.unwrap();
    crew.pick_mode(&chat, "default").await;
    crew.stop_while_reopening(&chat, AskRules::All).await;
    crew.until_it_has(&chat, AskRules::All).await;
    assert_eq!(crew.sets(), ["default"]);

    std::fs::write(&fails, "").unwrap();
    crew.turn(&chat, "mode").await.unwrap();
    assert!(crew.hooks_still_off(id));
    assert_eq!(crew.sets(), ["default", "default"]);
    crew.stop_agents().await;
}

/// The agent may still finish a reopen that failed for the host, over the one
/// before it that worked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_reopen_also_forgets_the_rules_of_the_one_before_it() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "rules-overtaken";
    let fails = crew.host.state().join("resume-fails");
    let path = fails.to_string_lossy().to_string();
    let env = [
        ("MOCK_RESUME_DELAY", "1"),
        ("MOCK_RESUME_FAIL", path.as_str()),
    ];
    let chat = crew.hire(id, &env, just_does_it).await;
    crew.stop_while_reopening(&chat, AskRules::All).await;
    std::fs::write(&fails, "").unwrap();
    crew.turn(&chat, "mode").await.unwrap();
    let agent = crew.agent(&chat).await;
    let rules = crew.host.acp.ask_rules_of(&agent, &chat).await.unwrap();
    assert_eq!(rules, Some(AskRules::None));

    std::fs::remove_file(&fails).unwrap();
    crew.set(id, |member| member.approvals = Ask);
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [
            request("new", "noTimers"),
            request("resume", "all"),
            request("resume", "noTimers"),
            request("resume", "all"),
        ]
    );
    crew.stop_agents().await;
}

/// The chat went to another agent while a turn on the old one got ready. A
/// reopen there would take it back, and two agents would have the chat.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_whose_chat_went_to_another_does_not_reopen_it() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let chat = crew.hire("rules-left", &[], |_| {}).await;
    let old = crew.agent(&chat).await;
    let log = crew.log.to_string_lossy().to_string();
    let env = [("MOCK_REQUEST_LOG", log.as_str())];
    let new = crew.host.spawn_agent(&env).await;
    let acp = &crew.host.acp;
    let home = acp.launch_recipe(&chat).unwrap().cwd;
    let opens = acp.resume_session(&new, chat.clone(), home, Vec::new(), None);
    opens.await.unwrap();
    assert_eq!(acp.owns_session(&old, chat.clone()).await, Ok(false));

    let held = acp.hold_ask_rules(&old, &chat, AskRules::NoTimers).await;
    assert!(
        matches!(held, Err(NoAskRules::NotReopened(_))),
        "it was not refused: {held:?}"
    );
    assert_eq!(acp.owns_session(&old, chat.clone()).await, Ok(false));
    assert_eq!(crew.agent(&chat).await, new);
    assert_eq!(
        crew.opened(),
        [request("new", "all"), request("resume", "all")]
    );
    crew.stop_agents().await;
}

/// A mode that accepts edits keeps doing so.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_rules_follow_the_mode_of_the_chat() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let edits = |member: &mut CrewMember| member.brain.mode = Some("acceptEdits".into());
    let chat = crew.hire("rules-mode", &[], edits).await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(crew.opened(), [request("new", "allButEdits")]);

    crew.pick_mode(&chat, "default").await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [request("new", "allButEdits"), request("resume", "all")]
    );
    crew.stop_agents().await;
}

/// Reopening would stop what the agent still does, and going on would let it
/// act unasked: the turn does not start, and the user hears what runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_that_cannot_be_reopened_does_not_go_on() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let busy = crew.hire("rules-busy", &[], just_does_it).await;
    crew.turn(&busy, "autonomous").await.unwrap();
    crew.until_it_works(&busy, true).await;
    crew.set("rules-busy", |member| member.approvals = Ask);
    let work = BackgroundWork {
        unprompted: true,
        ..BackgroundWork::default()
    };
    assert_eq!(crew.why_not(&busy).await, CannotAskWhy::StillWorking(work));
    assert_eq!(crew.opened(), [request("new", "noTimers")]);

    // Also when only the rule for edits is missing: what the user allowed for
    // them would run unasked.
    let edits = |member: &mut CrewMember| member.brain.mode = Some("acceptEdits".into());
    let serves = crew.hire("rules-serves", &[], edits).await;
    crew.turn(&serves, "leave-open").await.unwrap();
    crew.pick_mode(&serves, "default").await;
    let work = BackgroundWork {
        commands: vec!["npm run watch".to_string()],
        ..BackgroundWork::default()
    };
    assert_eq!(
        crew.why_not(&serves).await,
        CannotAskWhy::StillWorking(work)
    );

    let refuses = [("MOCK_RESUME_OK", "0")];
    let chat = crew.hire("rules-refused", &refuses, just_does_it).await;
    crew.set("rules-refused", |member| member.approvals = Ask);
    assert_eq!(crew.why_not(&chat).await, CannotAskWhy::NotReopened);
    crew.stop_agents().await;
}

#[test]
fn a_chat_is_opened_to_ask_about_what_its_member_asks_about() {
    let rules = |approvals, mode: Option<&str>| {
        let mut member = test_member("ana");
        member.approvals = approvals;
        member.brain.mode = mode.map(str::to_string);
        opening_ask_rules(&CrewState::default(), &member, &Place::Personal)
    };
    assert_eq!(rules(Ask, None), AskRules::All);
    assert_eq!(rules(Ask, Some("bypassPermissions")), AskRules::All);
    assert_eq!(rules(Ask, Some("acceptEdits")), AskRules::AllButEdits);
    assert_eq!(rules(Ask, Some("auto")), AskRules::AllButEdits);
    assert_eq!(rules(AllowAll, None), AskRules::NoTimers);
    assert_eq!(rules(AllowAll, Some("default")), AskRules::NoTimers);

    // The chat for a group also asks when the group has its members ask.
    let in_group = |approvals: &str| {
        let group = json!({
            "id": "shop", "name": "Shop team", "members": ["ana"], "approvals": approvals
        });
        let crew = CrewState {
            groups: vec![serde_json::from_value(group).unwrap()],
            ..CrewState::default()
        };
        let mut member = test_member("ana");
        member.approvals = AllowAll;
        let shop = Place::Group {
            id: "shop".to_string(),
        };
        opening_ask_rules(&crew, &member, &shop)
    };
    assert_eq!(in_group("ask"), AskRules::All);
    assert_eq!(in_group("allowAll"), AskRules::NoTimers);

    // Work of its own always asks, and work of others while one of them does.
    let outside = |place: Place, others: SubagentApprovals| {
        let mut ana = test_member("ana");
        ana.approvals = AllowAll;
        let mut ben = test_member("ben");
        ben.approvals = others;
        let crew = CrewState {
            members: vec![ana.clone(), ben],
            ..CrewState::default()
        };
        opening_ask_rules(&crew, &ana, &place)
    };
    assert_eq!(outside(Place::Teammates, Ask), AskRules::All);
    assert_eq!(outside(Place::Teammates, AllowAll), AskRules::NoTimers);
    assert_eq!(outside(Place::Initiative, AllowAll), AskRules::All);
}
