#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The chat of a member is opened, resumed and loaded without Claude's own
//! timers, and that of one that asks with rules that make Claude ask, whatever
//! its settings files allow. A scripted agent writes down the requests it gets.

use std::path::PathBuf;
use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};
use serde_json::{json, Value};

use super::cannot_ask::CannotAskWhy;
use super::chat::open_member_chat;
use super::model::{CrewGroup, CrewMember};
use super::rooms::store::{RoomStore, DB_FILE_NAME};
use super::rooms::{test_install, RoomsEngine, RoomsSink};
use super::store::CrewStore;
use super::{installed_for_test, test_member};
use crate::acp::chat_turn::{live_owner, owner_for_send};
use crate::acp::claude_limit::real_loop_tests::Host;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::limit_runtime::{relaunch, Relaunch};
use crate::acp::manager::{AskRules, ChildOrigin, SessionCreationContext};
use crate::acp::orchestrator::SubagentApprovals::{AllowAll, Ask};
use crate::acp::work_turn::WorkTurn;
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnError, PromptTurnRequest, TurnOrigin};

const MODES: &str = "default;default,acceptEdits,bypassPermissions";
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

struct Crew {
    host: Host,
    store: Arc<CrewStore>,
    log: PathBuf,
}

impl Crew {
    async fn start() -> Option<Self> {
        let host = Host::start(&[("default", 10.0)], "default").await?;
        let log = host.state().join("requests.jsonl");
        Some(Self {
            host,
            store: installed_for_test(),
            log,
        })
    }

    fn set(&self, id: &str, edit: impl FnOnce(&mut CrewMember)) {
        let stored = self.store.state().member(id).cloned();
        let mut member = stored.unwrap_or_else(|| test_member(id));
        edit(&mut member);
        self.store.upsert_member(member, None).unwrap();
    }

    async fn hire(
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
        SessionId(chat.expect("the member chat opens"))
    }

    /// The groups, without which every chat counts as one of unknown work.
    fn install_rooms(&self) -> test_install::Installed {
        test_install::install(RoomsEngine::new(
            RoomStore::open(&self.host.state().join(DB_FILE_NAME)).unwrap(),
            Arc::clone(&self.store),
            Arc::clone(&self.host.acp),
            Arc::clone(&self.host.relay),
            RoomsSink::new(),
            Box::new(|_| None),
        ))
    }

    async fn agent(&self, chat: &SessionId) -> AgentId {
        let owner = live_owner(&self.host.acp, chat).await;
        owner.expect("a live agent")
    }

    async fn turn(&self, chat: &SessionId, text: &str) -> Result<(), PromptTurnError> {
        let agent = owner_for_send(&self.host.acp, chat).await.unwrap();
        let content = vec![ContentBlock::Text(TextContent::new(text))];
        let request = PromptTurnRequest {
            agent_id: agent,
            session_id: chat.clone(),
            content: content.clone(),
            record_content: content,
            turn_id: Some(format!("client-turn-{}", uuid::Uuid::new_v4())),
            origin: TurnOrigin::User,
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

    async fn why_not(&self, chat: &SessionId) -> CannotAskWhy {
        match self.turn(chat, "mode").await {
            Err(PromptTurnError::CannotAsk(refusal)) => refusal.why,
            other => panic!("the turn was not refused: {other:?}"),
        }
    }

    async fn move_account(&self, chat: &SessionId) {
        let old = self.agent(chat).await;
        let moving = self.host.acp.begin_host_move(chat).await;
        let moved = relaunch(&self.host.acp, &moving, chat, Some(&old), "claude-limit").await;
        assert!(matches!(moved, Ok(Relaunch::Done(new)) if new != old));
    }

    fn requests(&self) -> Vec<(String, Value)> {
        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        let lines = log.lines().map(|line| {
            let mut request: Value = serde_json::from_str(line).unwrap();
            let method = request["method"].as_str().unwrap().to_string();
            (method, request["params"].take())
        });
        lines.collect()
    }

    /// Every request that opened a session so far, with its options.
    fn opened(&self) -> Vec<(String, Value)> {
        let requests = self.requests().into_iter();
        requests
            .filter(|(method, _)| method != "session/set_config_option")
            .map(|(method, params)| (method, params["_meta"]["claudeCode"]["options"].clone()))
            .collect()
    }

    async fn stop_agents(&self) {
        for agent in self.host.acp.list_agents() {
            let _ = self.host.acp.kill(&agent).await;
        }
    }
}

fn request(kind: &str, rules: &str) -> (String, Value) {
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
    let just_does_it = |member: &mut CrewMember| member.approvals = AllowAll;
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

/// Claude reads the rules when a session starts, so the open one is replaced
/// before the first turn that has to ask, on the same agent and with the
/// options it had.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_that_has_to_ask_from_now_on_gets_a_new_session_first() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "rules-change";
    let env = [("MOCK_AUTO_APPROVE", "false")];
    let chat = crew
        .hire(id, &env, |member| member.approvals = AllowAll)
        .await;
    crew.turn(&chat, "mode").await.unwrap();
    let agent = crew.agent(&chat).await;
    assert_eq!(crew.opened(), [request("new", "noTimers")]);

    crew.set(id, |member| member.approvals = Ask);
    crew.turn(&chat, "mode").await.unwrap();
    let reopened = [request("new", "noTimers"), request("resume", "all")];
    assert_eq!(crew.opened(), reopened);
    assert_eq!(crew.agent(&chat).await, agent);
    let set = crew.requests().into_iter().filter_map(|(_, params)| {
        Some((
            params.get("configId")?.as_str()?.to_string(),
            params["value"].clone(),
        ))
    });
    assert_eq!(
        set.collect::<Vec<_>>(),
        [("auto_approve".to_string(), json!("false"))]
    );

    // Once is enough. On "Just do it" the host answers the questions itself.
    crew.turn(&chat, "mode").await.unwrap();
    crew.set(id, |member| member.approvals = AllowAll);
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(crew.opened(), reopened);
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

    let agent = crew.agent(&chat).await;
    let picked = crew
        .host
        .acp
        .set_mode(&agent, chat.clone(), "default".into());
    picked.await.unwrap();
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [request("new", "allButEdits"), request("resume", "all")]
    );
    crew.stop_agents().await;
}

/// Reopening would stop what the agent still does, and going on would let it
/// act unasked: the turn does not start.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_that_cannot_be_reopened_does_not_go_on() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let allow = |member: &mut CrewMember| member.approvals = AllowAll;
    let busy = crew.hire("rules-busy", &[], allow);
    let busy = busy.await;
    crew.turn(&busy, "autonomous").await.unwrap();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let agents = crew.host.acp.list_agent_summaries_with_ownership().await;
        if agents.iter().any(|a| a.working_sessions.contains(&busy.0)) {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "no work was seen");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    crew.set("rules-busy", |member| member.approvals = Ask);
    assert_eq!(crew.why_not(&busy).await, CannotAskWhy::StillWorking);
    assert_eq!(crew.opened(), [request("new", "noTimers")]);

    let refuses = [("MOCK_RESUME_OK", "0")];
    let chat = crew.hire("rules-refused", &refuses, allow).await;
    crew.set("rules-refused", |member| member.approvals = Ask);
    assert_eq!(crew.why_not(&chat).await, CannotAskWhy::NotReopened);
    crew.stop_agents().await;
}

#[test]
fn a_chat_is_opened_to_ask_when_a_rule_of_its_member_can_ask() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let rules = |id: &str, approvals, mode: Option<&str>| {
        let mut member = test_member(id);
        member.approvals = approvals;
        member.brain.mode = mode.map(str::to_string);
        store.upsert_member(member.clone(), None).unwrap();
        store.opening_ask_rules(&member)
    };
    assert_eq!(rules("ana", Ask, None), AskRules::All);
    assert_eq!(rules("ana", Ask, Some("bypassPermissions")), AskRules::All);
    assert_eq!(
        rules("ana", Ask, Some("acceptEdits")),
        AskRules::AllButEdits
    );
    assert_eq!(rules("ana", AllowAll, None), AskRules::NoTimers);

    let mut group = CrewGroup {
        id: "desk".to_string(),
        name: "Desk".to_string(),
        members: vec!["ana".to_string()],
        lead: None,
        brief: String::new(),
        hop_cap: 3,
        approvals: Ask,
        archived: false,
        revision: 0,
    };
    store.upsert_group(group.clone()).unwrap();
    assert_eq!(rules("ana", AllowAll, None), AskRules::All);
    group.approvals = AllowAll;
    store.upsert_group(group).unwrap();
    assert_eq!(rules("ana", AllowAll, None), AskRules::NoTimers);
}
