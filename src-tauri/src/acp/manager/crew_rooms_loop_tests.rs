//! The rule of a group for what its members do, through the production driver
//! with the group's transcripts open: it holds for all work that a turn of
//! the group began, whatever the host calls the turns that go on with it.

use std::collections::HashSet;
use std::sync::OnceLock;

use super::*;
use crate::acp::work_turn::WorkTurn;
use crate::crew::rooms::model::{chat_turn_id, Entry, Target};
use crate::crew::rooms::store::{RoomStore, DB_FILE_NAME};
use crate::crew::rooms::{test_install, wakes_for, RoomsEngine, RoomsSink};
use crate::crew::CrewGroup;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnError, PromptTurnRequest,
    RunningPrompt, TurnOrigin,
};
use crate::web::WsRelaySink;

const GROUP: &str = "loop-rooms";
const MEMBER: &str = "loop-rooms-member";

/// Installs the engine on the agents' own threads, where the driver looks for
/// it when an agent asks.
#[derive(Default)]
struct OnDriver(OnceLock<Arc<RoomsEngine>>);

impl EventSink for OnDriver {
    fn emit(&self, _event: &AcpEvent) {
        let thread = std::thread::current();
        let of_agent = thread
            .name()
            .is_some_and(|name| name.starts_with("acp-agent-"));
        if let Some(engine) = self.0.get().filter(|_| of_agent) {
            std::mem::forget(test_install::install(Arc::clone(engine)));
        }
    }
}

/// The turn a request is for, and whether the user was asked.
type Request = (String, bool);

fn asks(turn: &str) -> Request {
    (turn.to_string(), true)
}

fn acts_alone(turn: &str) -> Request {
    (turn.to_string(), false)
}

/// A member that is allowed everything, in one group.
struct Room {
    member: Member,
    engine: Arc<RoomsEngine>,
    relay: Arc<WsRelaySink>,
    /// The ids of its requests so far, and the newest one.
    seen: HashSet<String>,
    newest: String,
}

impl Room {
    async fn start() -> Self {
        let relay = Arc::new(WsRelaySink::new());
        let sink = RoomsSink::new();
        let on_driver = Arc::new(OnDriver::default());
        let sinks: Vec<Arc<dyn EventSink>> = vec![relay.clone(), sink.clone(), on_driver.clone()];
        let member = Member::start_with(MEMBER, sinks).await;
        let engine = RoomsEngine::new(
            RoomStore::open(&member.dir.path().join(DB_FILE_NAME)).expect("transcripts"),
            crate::crew::installed_for_test(),
            member.acp.clone(),
            relay.clone(),
            sink,
            Box::new(|_| None),
        );
        assert!(on_driver.0.set(Arc::clone(&engine)).is_ok());
        let room = Self {
            member,
            engine,
            relay,
            seen: HashSet::new(),
            newest: String::new(),
        };
        room.set_approvals(SubagentApprovals::Ask);
        room
    }

    fn set_approvals(&self, approvals: SubagentApprovals) {
        let group = json!({
            "id": GROUP, "name": "Loop", "members": [MEMBER], "lead": MEMBER, "brief": ""
        });
        let mut group: CrewGroup = serde_json::from_value(group).expect("group");
        group.approvals = approvals;
        let crew = crate::crew::installed_for_test();
        crew.upsert_group(group).expect("group saved");
    }

    /// Saves a rule that lets the member run commands.
    fn allows_commands(&self) {
        let command = json!({
            "requestId": "loop-command", "agentId": self.member.agent.0,
            "sessionId": self.member.chat.0, "memberId": MEMBER, "createdAt": 1,
            "toolCallId": "call", "kind": "execute", "title": "ls", "toolName": "Bash",
            "options": [], "preview": "", "state": "pending",
        });
        let command = serde_json::from_value(command).expect("request");
        let crew = crate::crew::installed_for_test();
        crew.rule_from_request(&command, None, None).expect("rule");
    }

    /// The chat's name for a new turn of the group.
    fn group_turn(&self) -> String {
        let state = crate::crew::installed_for_test().state();
        let member = state.member(MEMBER).expect("member");
        let target = Target {
            member_id: MEMBER.to_string(),
            name: member.name.clone(),
            hire: i64::try_from(member.created_at).expect("hire"),
        };
        let store = self.engine.store();
        let posted = store.post(GROUP, "Go", &[], vec![target], None, 1);
        let turn = posted.expect("posted").into_iter().find_map(|entry| {
            let Entry::Turn(turn) = entry else {
                return None;
            };
            Some(chat_turn_id(&turn.id))
        });
        turn.expect("a turn")
    }

    async fn begin(&self, tool: &str, turn: &str, origin: TurnOrigin) -> RunningPrompt {
        for _ in 0..2000 {
            let request = PromptTurnRequest {
                agent_id: self.member.agent.clone(),
                session_id: self.member.chat.clone(),
                content: said(tool),
                record_content: said(tool),
                turn_id: Some(turn.to_string()),
                origin,
            };
            match accept_prompt_turn(&self.member.acp, &self.relay, request).await {
                Ok(PromptAdmission::Running(running)) => return running,
                Err(PromptTurnError::Busy { .. }) => {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                _ => panic!("{turn} did not start"),
            }
        }
        panic!("the chat stayed busy before {turn}");
    }

    async fn end(&self, running: RunningPrompt) {
        let ended = complete_prompt_turn(&self.member.acp, running);
        let ended = tokio::time::timeout(Duration::from_secs(30), ended).await;
        let reason = ended.expect("turn bounded").expect("turn completes");
        assert_eq!(reason, StopReason::EndTurn);
    }

    /// The member's agent goes on with what waits for the file `go`.
    fn go(&self) {
        let go = format!("{MEMBER}-chat/go");
        std::fs::write(self.member.dir.path().join(go), "").expect("go");
    }

    /// The next request of the chat or of its sub-agents. The user allows one
    /// that asks.
    async fn next(&mut self, agent: &AgentId) -> Request {
        for _ in 0..2000 {
            let view = crate::crew::installed_for_test().requests.view();
            let requests = view["requests"].as_array().expect("requests");
            let new = requests.iter().find(|request| {
                let id = request["requestId"].as_str().expect("request id");
                request["sessionId"] == self.member.chat.0.as_str() && !self.seen.contains(id)
            });
            let Some(request) = new else {
                tokio::time::sleep(Duration::from_millis(5)).await;
                continue;
            };
            let id = request["requestId"].as_str().expect("request id");
            self.seen.insert(id.to_string());
            self.newest = id.to_string();
            let asked = request["state"] == "pending";
            if asked {
                let allow = Some("allow".to_string());
                let answered = self.member.acp.respond_permission(agent, id.into(), allow);
                answered.await.expect("permission answered");
            } else {
                assert_eq!(request["state"], "auto_allowed");
            }
            let turn = request["turnId"].as_str().unwrap_or_default();
            return (turn.to_string(), asked);
        }
        panic!("nothing was requested");
    }

    /// The member edits a file in the turn `turn`.
    async fn acts(&mut self, turn: &str, origin: TurnOrigin) -> Request {
        self.uses("edit", turn, origin).await
    }

    async fn uses(&mut self, tool: &str, turn: &str, origin: TurnOrigin) -> Request {
        let running = self.begin(tool, turn, origin).await;
        let agent = self.member.agent.clone();
        let request = self.next(&agent).await;
        self.end(running).await;
        request
    }

    /// The member edits a file once the turn `turn` is over.
    async fn acts_after(&mut self, turn: &str, origin: TurnOrigin) -> Request {
        let running = self.begin("late", turn, origin).await;
        self.end(running).await;
        self.go();
        let agent = self.member.agent.clone();
        self.next(&agent).await
    }

    /// A sub-agent the member's chat starts now, on a connection of its own.
    async fn helper(&self, name: &str) -> (AgentId, SessionId) {
        let (acp, chat) = (&self.member.acp, &self.member.chat.0);
        let agent = spawn(acp, self.member.dir.path()).await;
        let home = self.member.dir.path().join(name);
        std::fs::create_dir(&home).expect("home");
        let origin = ChildOrigin {
            root_session_id: chat.clone(),
            parent_session_id: chat.clone(),
            parent_dispatch_id: None,
            dispatch_id: format!("termul-subagent:{name}"),
            depth: 1,
            auto_approve: true,
            work: WorkTurn::of_chat(chat),
        };
        let context = SessionCreationContext {
            ephemeral: true,
            child_origin: Some(origin),
            ..SessionCreationContext::default()
        };
        let home = home.to_string_lossy().into_owned();
        let created = acp.new_session_with_context(&agent, home, vec![], context);
        let session = created.await.expect("helper session").session_id;
        (agent, session)
    }

    async fn helper_acts(&mut self, helper: &(AgentId, SessionId)) -> Request {
        self.helper_uses("edit", helper).await
    }

    async fn helper_uses(&mut self, tool: &str, helper: &(AgentId, SessionId)) -> Request {
        let acp = self.member.acp.clone();
        let started = acp.start_prompt(&helper.0, helper.1.clone(), said(tool), None, None);
        let started = started.await.expect("helper turn");
        let request = self.next(&helper.0).await;
        let ended = tokio::time::timeout(Duration::from_secs(30), acp.wait_prompt(started)).await;
        ended.expect("turn bounded").expect("turn completes");
        request
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn all_work_keeps_the_rule_of_the_turn_that_began_it() {
    if super::super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let mut room = Room::start().await;
    let _installed = test_install::install(Arc::clone(&room.engine));
    let (host, user) = (TurnOrigin::Host, TurnOrigin::User);
    room.allows_commands();

    // The host restarted since the work began.
    let lost = "subagent-wake-lost";
    assert_eq!(room.acts(lost, host).await, asks(lost));
    let (_, asked) = room.uses("command", "subagent-wake-lost-2", host).await;
    assert!(asked, "a rule for commands does not count");

    let group = room.group_turn();
    assert_eq!(room.acts(&group, host).await, asks(&group));
    let edited = format!("crew-edit-{}", room.newest);
    let helper = room.helper("group-helper").await;
    assert_eq!(room.helper_acts(&helper).await, asks(&group));
    for goes_on in [
        "subagent-wake-1",
        "claude-limit-1",
        "codex-limit-1",
        "antigravity-limit-1",
    ] {
        assert_eq!(room.acts(goes_on, host).await, asks(&group), "{goes_on}");
    }
    let late = room.acts_after("subagent-wake-2", host).await;
    assert_eq!(late, asks(&group));
    assert_eq!(room.acts(&edited, user).await, asks(&group));

    // The user writes to the member, whose sub-agent still works.
    let held = room.begin("held", "own-1", user).await;
    assert_eq!(room.helper_acts(&helper).await, asks(&group));
    let own_helper = room.helper("own-helper").await;
    assert_eq!(room.helper_acts(&own_helper).await, acts_alone("own-1"));
    room.go();
    room.end(held).await;
    assert_eq!(room.helper_acts(&helper).await, asks(&group));
    let wake = room.acts("subagent-wake-3", host).await;
    assert_eq!(wake, acts_alone("own-1"));
    let late = room.acts_after("claude-limit-2", host).await;
    assert_eq!(late, acts_alone("own-1"));
    let edited = format!("crew-edit-{}", room.newest);
    assert_eq!(room.acts(&edited, user).await, acts_alone("own-1"));

    // The member starts an idea of its own. A person who starts one asks for it.
    // That needs a mode that is known to ask.
    crate::crew::installed_for_test().chat_offers(&room.member.chat.0, "claude-acp", "default");
    let alone = "idea-loop-self";
    assert_eq!(room.acts(alone, host).await, asks(alone));
    let alone_helper = room.helper("alone-helper").await;
    assert_eq!(room.helper_acts(&alone_helper).await, asks(alone));
    let wake = room.acts("subagent-wake-5", host).await;
    assert_eq!(wake, asks(alone));
    let theirs = "idea-loop";
    assert_eq!(room.acts(theirs, user).await, acts_alone(theirs));
    assert_eq!(room.helper_acts(&alone_helper).await, asks(alone));

    // Its rule for commands counts only in work somebody asked for.
    let command = "idea-loop-2-self";
    assert_eq!(room.uses("command", command, host).await, asks(command));
    let helper_runs = room.helper_uses("command", &alone_helper).await;
    assert_eq!(helper_runs, asks(alone));
    let wake = room.uses("command", "subagent-wake-6", host).await;
    assert_eq!(wake, asks(command));
    let ruled = room.group_turn();
    let ruled_runs = room.uses("command", &ruled, host).await;
    assert_eq!(ruled_runs, acts_alone(&ruled));

    // The group's sub-agent reports after that.
    wakes_for(&room.member.chat.0, "subagent-wake-4", group.clone());
    let wake = room.acts("subagent-wake-4", host).await;
    assert_eq!(wake, asks(&group));

    // The agent's own sub-agent of the user's turn goes on in the group's. The
    // chat may have written to it before the host hears of that, so it asks
    // while that turn runs, and stays the user's.
    let native = room.uses("native", "own-3", user).await;
    assert_eq!(native, acts_alone("own-3"));
    let of_group = room.group_turn();
    assert_eq!(room.uses("native", &of_group, host).await, asks("own-3"));
    let native = room.uses("native", "own-4", user).await;
    assert_eq!(native, acts_alone("own-3"));
    let of_group = room.group_turn();
    let told = room.uses("native-told", &of_group, host).await;
    assert_eq!(told, asks(&of_group));
    let native = room.uses("native", "own-5", user).await;
    assert_eq!(native, asks(&of_group));
    // It ends while the user talks to the member, which may go on with what it
    // did for the group.
    let ended = room.uses("native-ends", "own-6", user).await;
    assert_eq!(ended, asks("own-6"));
    let theirs = "idea-loop-3-self";
    assert_eq!(room.uses("native", theirs, host).await, asks(theirs));
    // The same for an idea, also when the agent goes on after the turn and in
    // the next one. Then it is over.
    let running = room.begin("native-late", "own-7", user).await;
    room.end(running).await;
    room.go();
    let agent = room.member.agent.clone();
    assert_eq!(room.next(&agent).await, asks("own-7"));
    assert_eq!(room.acts("own-8", user).await, asks("own-8"));
    assert_eq!(room.acts("own-9", user).await, acts_alone("own-9"));
    // Who never had such work done hears no question.
    let brief = room.uses("brief", "own-10", user).await;
    assert_eq!(brief, acts_alone("own-10"));
    assert_eq!(room.acts("own-11", user).await, acts_alone("own-11"));

    room.set_approvals(SubagentApprovals::AllowAll);
    let open = room.group_turn();
    assert_eq!(room.acts(&open, host).await, acts_alone(&open));

    // The user lets the member go while both sub-agents still work.
    room.set_approvals(SubagentApprovals::Ask);
    crate::crew::installed_for_test()
        .let_go(MEMBER)
        .expect("let go");
    assert_eq!(room.helper_acts(&helper).await, asks(&group));
    let asked = room.member.asked.0.lock().len();
    let acp = room.member.acp.clone();
    let started = acp.start_prompt(
        &own_helper.0,
        own_helper.1.clone(),
        said("edit"),
        None,
        None,
    );
    let started = started.await.expect("helper turn");
    let ended = tokio::time::timeout(Duration::from_secs(30), acp.wait_prompt(started)).await;
    assert_eq!(ended.expect("not asked"), Ok(StopReason::EndTurn));
    assert_eq!(room.member.asked.0.lock().len(), asked);

    for agent in [
        &room.member.agent,
        &helper.0,
        &own_helper.0,
        &alone_helper.0,
    ] {
        let _ = room.member.acp.kill(agent).await;
    }
}
