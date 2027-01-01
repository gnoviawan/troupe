//! A group set to "Ask me first" has a member on "Just do it" ask in all work
//! it does for the group, also in a mode that never asks. The member's own
//! turns run in its own mode. The group has a chat of its own; work from before
//! that goes on in the member's. The host looks members up in the installed
//! crew, so each test has a member and a group of its own there, and runs on one
//! thread, where the rooms are installed.

use super::*;
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::work_turn::WorkTurn;
use crate::crew::asking::AskLevel;
use crate::crew::rooms::model::ByRoutine;
use crate::crew::rooms::{test_install, turn_asks_for, AsksFor};

#[path = "phone_turns_tests.rs"]
mod phone_turns_tests;
#[path = "said_tests.rs"]
mod said_tests;

const OWN: Option<&str> = Some("bypassPermissions");
const ASKING: Option<&str> = Some("default");
/// A message, an idea a person started, a routine request and a routine: none
/// goes on with what the chat did before.
const OWN_TURNS: [&str; 4] = ["own-1", "idea-1", "routine-ask-1", "routine-1"];
const MODES: [&str; 3] = ["default", "acceptEdits", "bypassPermissions"];

/// A member on "Just do it", with `bypassPermissions` chosen for it.
struct Room {
    host: Host,
    member: &'static str,
    ends: VecDeque<oneshot::Sender<()>>,
    prompts: Prompts,
    _installed: test_install::Installed,
}

fn prompt(chat: &str, member: &str, id: &str, origin: TurnOrigin) -> PromptTurnRequest {
    let blocks = vec![ContentBlock::Text(TextContent::new("Go on"))];
    PromptTurnRequest {
        agent_id: agent_of(member),
        session_id: SessionId(chat.to_string()),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some(id.to_string()),
        origin,
    }
}

impl Room {
    async fn open(member: &'static str, turns: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let history = history(dir.path(), &[member]).await;
        let crew = crate::crew::installed_for_test();
        let mut hired = test_member(member);
        hired.approvals = SubagentApprovals::AllowAll;
        hired.brain.mode = OWN.map(str::to_string);
        let view = crew.upsert_member(hired, None).unwrap();
        let hire = view.state.member(member).unwrap().created_at;
        let id = MemberId::parse(member).unwrap();
        crew.set_member_chat(&id, hire, Some(&chat_of(member)))
            .unwrap();
        let host = start(dir, crew, Some(history));
        let installed = test_install::install(Arc::clone(&host.engine));
        let (turns, ends) = holds(turns);
        let prompts = host.agent(member, turns);
        host.starts_in(member, "bypassPermissions", &MODES);
        let room = Self {
            host,
            member,
            ends,
            prompts,
            _installed: installed,
        };
        room.set_group(SubagentApprovals::Ask);
        let crew = &room.host.crew;
        crew.chat_in_group(member, &room.group(), &room.group_chat());
        room
    }

    fn group(&self) -> String {
        format!("{}-group", self.member)
    }

    fn own_chat(&self) -> String {
        chat_of(self.member)
    }

    fn group_chat(&self) -> String {
        chat_in(&self.group(), self.member)
    }

    fn set_group(&self, approvals: SubagentApprovals) {
        let mut group = group(&[self.member], Some(self.member));
        group.id = self.group();
        group.approvals = approvals;
        self.host.crew.upsert_group(group).unwrap();
    }

    /// Posts a message in the group. Answers its turn.
    fn posts(&self) -> Turn {
        let entries = self.host.engine.send(&self.group(), "Go", &[], None);
        let turn = entries.unwrap().into_iter().find_map(|entry| match entry {
            Entry::Turn(turn) => Some(*turn),
            Entry::Message(_) => None,
        });
        turn.unwrap()
    }

    /// Posts for the run of a routine. Answers its turn.
    fn routine_posts(&self, run: &str) -> Turn {
        let by = ByRoutine {
            id: "a-routine".to_string(),
            name: "Plan".to_string(),
            run_id: run.to_string(),
        };
        let posted = self
            .host
            .engine
            .post_routine(&self.group(), None, "Go", &by);
        posted.unwrap()
    }

    /// The mode the member's own chat runs the turn `id` in, which then ends.
    async fn mode_of(&mut self, id: &str, origin: TurnOrigin) -> Option<String> {
        self.mode_of_in(&self.own_chat(), id, origin).await
    }

    async fn mode_of_in(&mut self, chat: &str, id: &str, origin: TurnOrigin) -> Option<String> {
        let running = self.begins(chat, id, origin);
        let sink = &self.host.engine.sink;
        self.host
            .wait("the turn", || {
                sink.running_turn(chat).as_deref() == Some(id)
            })
            .await;
        let mode = self.host.mode_in(chat).await;
        release(&mut self.ends);
        assert!(running.await.unwrap(), "{id}");
        mode
    }

    /// Runs the turn `id` once the chat is free. Answers whether it ran.
    fn begins(&self, chat: &str, id: &str, origin: TurnOrigin) -> tokio::task::JoinHandle<bool> {
        let (acp, relay) = (Arc::clone(&self.host.acp), Arc::clone(&self.host.relay));
        let (chat, member, id) = (chat.to_string(), self.member, id.to_string());
        tokio::spawn(async move {
            loop {
                match run_prompt_turn(&acp, &relay, prompt(&chat, member, &id, origin)).await {
                    Err(PromptTurnError::Busy { .. }) => {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    ran => return ran.is_ok(),
                }
            }
        })
    }

    /// Runs the turn `id` in the group's chat if that is free.
    async fn tries(&self, id: &str, origin: TurnOrigin) -> bool {
        let request = prompt(&self.group_chat(), self.member, id, origin);
        run_prompt_turn(&self.host.acp, &self.host.relay, request)
            .await
            .is_ok()
    }

    /// The mode a turn of the group runs in, and that turn as the chat names
    /// it.
    async fn mode_of_a_group_turn(&mut self) -> (Option<String>, String) {
        let turn = self.posts();
        self.host.runs(&turn).await;
        let mode = self.host.mode_in(&self.group_chat()).await;
        release(&mut self.ends);
        assert_eq!(self.host.ended(&turn.id).await.state, TurnState::Done);
        (mode, chat_turn_id(&turn.id))
    }

    /// How far a device that may not approve may loosen `chat` now.
    fn reach(&self, chat: &str) -> Option<u8> {
        self.host.crew.asking_chat_reach(chat)
    }
}

#[tokio::test]
async fn all_work_for_an_asking_group_asks_and_the_members_own_keeps_its_mode() {
    let mut room = Room::open("mode-ana", 13).await;
    let chat = chat_of(room.member);
    let (user, by_host) = (TurnOrigin::User, TurnOrigin::Host);
    // The host restarted since the work of this one began.
    let lost = room.mode_of("subagent-wake-lost", by_host).await;
    assert_eq!(lost.as_deref(), ASKING);
    assert_eq!(room.mode_of("own-1", user).await.as_deref(), OWN);

    let (mode, group) = room.mode_of_a_group_turn().await;
    assert_eq!(mode.as_deref(), ASKING);
    let group_chat = room.group_chat();
    let moved = room.mode_of_in(&group_chat, "claude-limit-1", by_host);
    assert_eq!(moved.await.as_deref(), ASKING);
    assert_eq!(room.mode_of("own-2", user).await.as_deref(), OWN);
    // The host goes on with the member's own work.
    let moved = room.mode_of("claude-limit-2", by_host).await;
    assert_eq!(moved.as_deref(), OWN);

    // A sub-agent from before the group had a chat of its own.
    wakes_for(&chat, "subagent-wake-1", group.clone());
    // Another turn gets in first, and leaves the wake what it is for.
    assert_eq!(room.mode_of("own-3", user).await.as_deref(), OWN);
    let wake = room.mode_of("subagent-wake-1", by_host).await;
    assert_eq!(wake.as_deref(), ASKING);
    wakes_for(&chat, "subagent-wake-2", "own-3".to_string());
    let wake = room.mode_of("subagent-wake-2", by_host).await;
    assert_eq!(wake.as_deref(), OWN);

    let entry = json!({
        "requestId": "mode-ana-draft", "agentId": "gone", "sessionId": chat,
        "turnId": group, "memberId": room.member, "createdAt": 1, "toolCallId": "call",
        "title": "Send", "options": [], "preview": "", "state": "pending"
    });
    let entry = serde_json::from_value(entry).unwrap();
    room.host.crew.requests.insert(entry).unwrap();
    let edited = room.mode_of("crew-edit-mode-ana-draft", user).await;
    assert_eq!(edited.as_deref(), ASKING);

    // The group's sub-agent shares the mode of the chat.
    let helper = Arc::new(WorkTurn::new(Some(group)));
    helper_works(&chat, &helper);
    assert_eq!(room.mode_of("own-4", user).await.as_deref(), ASKING);
    drop(helper);
    assert_eq!(room.mode_of("own-5", user).await.as_deref(), OWN);

    room.set_group(SubagentApprovals::AllowAll);
    let (mode, _) = room.mode_of_a_group_turn().await;
    assert_eq!(mode.as_deref(), OWN);
}

#[tokio::test]
async fn a_routines_turn_asks_exactly_when_a_typed_one_does() {
    let mut room = Room::open("mode-eve", 4).await;
    for (rule, mode) in [
        (SubagentApprovals::Ask, ASKING),
        (SubagentApprovals::AllowAll, OWN),
    ] {
        room.set_group(rule);
        assert_eq!(room.mode_of_a_group_turn().await.0.as_deref(), mode);
        let turn = room.routine_posts(&format!("run-{rule:?}"));
        room.host.runs(&turn).await;
        let chat = room.group_chat();
        assert_eq!(room.host.mode_in(&chat).await.as_deref(), mode, "{rule:?}");
        release(&mut room.ends);
        assert_eq!(room.host.ended(&turn.id).await.state, TurnState::Done);
    }
}

/// The rule is looked up before the chat takes the turn, and again for each
/// request while it runs. Both have to say the same.
#[tokio::test]
async fn what_a_turn_will_work_for_is_what_it_works_for() {
    let host = host(&["ana"], Some("ana"));
    let (sink, chat) = (&host.engine.sink, chat_of("ana"));
    let announced = |wake: &str, turn: &str| sink.wakes_for(&chat, wake, turn.to_string());
    let (user, by_host) = (TurnOrigin::User, TurnOrigin::Host);
    for (turn, origin, wakes_for) in [
        ("subagent-wake-lost", by_host, None),
        ("codex-limit-lost", by_host, None),
        ("crew-1", by_host, None),
        ("claude-limit-1", by_host, None),
        ("own-1", user, None),
        ("subagent-wake-1", by_host, Some("crew-1")),
        ("claude-limit-2", by_host, None),
        ("subagent-wake-2", by_host, None),
        ("subagent-wake-3", by_host, Some("own-1")),
        ("subagent-wake-4", user, Some("crew-1")),
        ("own-2", user, None),
    ] {
        if let Some(began) = wakes_for {
            announced(turn, began);
        }
        let expected = sink.will_work_for(&chat, turn, origin);
        sink.note_prompt_accepted(&chat, Some(turn), origin);
        assert_eq!(sink.work_of_member(&chat), Some(expected), "{turn}");
    }
}

/// Nothing is installed here, as when the store of the groups did not open.
#[test]
fn without_the_groups_a_turn_that_goes_on_with_unknown_work_asks() {
    let asks_for = |turn: &str| turn_asks_for("mode-no-rooms", Some(turn), TurnOrigin::Host);
    for turn in ["subagent-wake-1", "claude-limit-1", "crew-1"] {
        assert_eq!(asks_for(turn), Some(AsksFor::Unknown), "{turn}");
    }
    for turn in OWN_TURNS {
        assert_eq!(asks_for(turn), None, "{turn}");
    }
}

#[tokio::test]
async fn a_groups_turn_keeps_its_mode_whatever_else_begins() {
    let mut room = Room::open("mode-ben", 2).await;
    let (own_chat, group_chat) = (room.own_chat(), room.group_chat());
    let turn = room.posts();
    room.host.runs(&turn).await;
    assert!(!room.tries("own-1", TurnOrigin::User).await);
    assert_eq!(room.host.mode_in(&group_chat).await.as_deref(), ASKING);

    // The member's own chat runs a turn at the same time, in its own mode.
    let own = room.begins(&own_chat, "own-2", TurnOrigin::User);
    let sink = &room.host.engine.sink;
    let runs = || sink.running_turn(&own_chat).as_deref() == Some("own-2");
    room.host.wait("the own turn", runs).await;
    assert_eq!(room.host.mode_in(&own_chat).await.as_deref(), OWN);
    assert_eq!(room.host.mode_in(&group_chat).await.as_deref(), ASKING);
    release(&mut room.ends);
    room.host.ended(&turn.id).await;
    release(&mut room.ends);
    assert!(own.await.unwrap());
}

#[tokio::test]
async fn a_device_that_may_not_approve_cannot_loosen_a_chat_that_works_for_a_group() {
    let mut room = Room::open("mode-cleo", 2).await;
    let (own, of_group) = (room.own_chat(), room.group_chat());
    assert_eq!(room.reach(&of_group), Some(0));
    let turn = room.posts();
    room.host.runs(&turn).await;
    assert_eq!(room.reach(&of_group), Some(0));
    assert_eq!(room.reach(&own), None, "it does nothing for the group");
    release(&mut room.ends);
    room.host.ended(&turn.id).await;
    assert_eq!(room.reach(&of_group), Some(0));

    // A sub-agent from before the group had a chat of its own.
    let helper = Arc::new(WorkTurn::new(Some(chat_turn_id(&turn.id))));
    helper_works(&own, &helper);
    assert_eq!(room.reach(&own), Some(0));
    drop(helper);
    assert_eq!(room.reach(&own), None);
}

#[tokio::test]
async fn a_turn_that_must_ask_and_cannot_is_refused_with_the_name_of_who_asks() {
    let mut room = Room::open("mode-dan", 2).await;
    let chat = chat_of(room.member);
    let (_, group) = room.mode_of_a_group_turn().await;
    room.host
        .starts_in(room.member, "bypassPermissions", &["bypassPermissions"]);
    let sent = room.prompts.lock().len();
    let turn = room.posts();
    let turn = room.host.ended(&turn.id).await;
    assert_eq!(turn.state, TurnState::Failed);
    assert_eq!(turn.reason.as_deref(), Some("cannot_ask_first"));
    assert_eq!(room.prompts.lock().len(), sent);
    let view = room.host.crew.view();
    let group_view = &view.asks.groups[&room.group()];
    assert_eq!(group_view[room.member].level, AskLevel::Some);

    let named = "Launch".to_string();
    let asks_for = |turn: &str| turn_asks_for(&chat, Some(turn), TurnOrigin::Host);
    assert_eq!(asks_for(&group), Some(AsksFor::Group(named.clone())));
    for turn in OWN_TURNS {
        assert_eq!(asks_for(turn), None, "{turn}");
    }
    let helper = Arc::new(WorkTurn::new(Some(group)));
    helper_works(&chat, &helper);
    for turn in OWN_TURNS {
        let helps = Some(AsksFor::Helper(Some(named.clone())));
        assert_eq!(asks_for(turn), helps, "{turn}");
    }
    drop(helper);

    // The member itself may go on in its own mode.
    let own = room.mode_of("own-1", TurnOrigin::User).await;
    assert_eq!(own.as_deref(), OWN);
}

/// A turn that got there under an ordinary id would count as the member's own.
#[tokio::test]
async fn in_the_chat_for_a_group_the_place_decides_whatever_the_turn_is_called() {
    let mut room = Room::open("mode-place", 2).await;
    let chat = room.group_chat();
    let mode = room.mode_of_in(&chat, "own-1", TurnOrigin::User).await;
    assert_eq!(mode.as_deref(), ASKING);
    room.set_group(SubagentApprovals::AllowAll);
    let mode = room.mode_of_in(&chat, "own-2", TurnOrigin::User).await;
    assert_eq!(mode.as_deref(), OWN);
}
