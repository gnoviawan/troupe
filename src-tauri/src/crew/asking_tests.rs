#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A member set to "Ask me first" runs every turn in a mode that asks. The
//! real-loop tests run a scripted agent that starts each process in the mode
//! `MOCK_MODES` names, also for a chat it resumes, and answers `mode` with the
//! mode it is in.

use std::sync::Arc;

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};

use super::super::chat_modes::ChatMode;
use super::*;
use crate::acp::chat_turn::{live_owner, owner_for_send};
use crate::acp::claude_limit::real_loop_tests::{texts, Host};
use crate::acp::manager::real_loop_tests::find_python;
use crate::acp::limit_runtime::{relaunch, send_notice, NotTaken, Relaunch};
use crate::crew::requests::{ApprovalRequest, RequestState};
use crate::crew::{chat::open_member_chat, installed_for_test, test_member};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnError, PromptTurnRequest, TurnOrigin};
use crate::web::sink::{AcpEvent, EventSink, WsRelaySink};

const CLAUDE_LIKE: &str = "bypassPermissions;default,acceptEdits,dontAsk,bypassPermissions";

struct Crew {
    host: Host,
    store: Arc<CrewStore>,
}

impl Crew {
    async fn start() -> Option<Self> {
        let host = Host::start(&[("default", 10.0)], "default").await?;
        let store = installed_for_test();
        Some(Self { host, store })
    }

    fn set(&self, id: &str, edit: impl FnOnce(&mut CrewMember)) {
        let mut member = self
            .store
            .state()
            .member(id)
            .cloned()
            .unwrap_or_else(|| test_member(id));
        edit(&mut member);
        self.store.upsert_member(member, None).unwrap();
    }

    /// The home chat of member `id`, on a scripted agent that reads `env` and
    /// runs as the agent the member names: its modes are judged as that one's.
    async fn open(&self, id: &str, env: &[(&str, &str)]) -> SessionId {
        let mut vars = vec![("MOCK_SESSION_IDS", "unique")];
        vars.extend(env);
        let mut config = self.host.mock_agent_config(&vars);
        let state = self.store.state();
        let agent = registry_id(&state.member(id).unwrap().brain.agent_id);
        config.config_id = Some(format!("acp-registry:{agent}"));
        let resolve = move |_: &str| Some(config.clone());
        let chat = open_member_chat(&self.host.acp, &self.store, id, &resolve).await;
        let chat = SessionId(chat.expect("the member chat opens"));
        // What a real spawn saves, for a reopen after the agent is gone.
        let recipe = self.host.acp.launch_recipe(&chat).unwrap();
        let agents = self.host.state().join(crate::automation::agents::FILE_NAME);
        crate::automation::agents::AgentRegistry::open(agents).record(&recipe.launch.config);
        chat
    }

    async fn hire(&self, id: &str, modes: &str, edit: impl FnOnce(&mut CrewMember)) -> SessionId {
        self.set(id, edit);
        self.open(id, &[("MOCK_MODES", modes)]).await
    }

    async fn agent(&self, chat: &SessionId) -> AgentId {
        live_owner(&self.host.acp, chat)
            .await
            .expect("a live agent")
    }

    /// Someone picks `mode` in the chat.
    async fn pick(&self, chat: &SessionId, mode: &str) {
        let agent = self.agent(chat).await;
        let set = self.host.acp.set_mode(&agent, chat.clone(), mode.into());
        set.await.unwrap();
    }

    /// The mode the next turn of `chat` runs in, as the agent tells it.
    async fn turn(&self, chat: &SessionId) -> Result<String, PromptTurnError> {
        self.turn_as(chat, "client-turn").await
    }

    /// The same for a turn of a group. This host has none, so it cannot tell
    /// whether that group asks.
    async fn group_turn(&self, chat: &SessionId) -> Result<String, PromptTurnError> {
        self.turn_as(chat, "crew").await
    }

    async fn turn_as(&self, chat: &SessionId, kind: &str) -> Result<String, PromptTurnError> {
        let agent = owner_for_send(&self.host.acp, chat).await.unwrap();
        let id = format!("{kind}-{}", uuid::Uuid::new_v4());
        let request = ask_for_mode(&agent, chat, &id, TurnOrigin::User);
        run_prompt_turn(&self.host.acp, &self.host.relay, request).await?;
        let records = self
            .host
            .log_until(chat, |records| {
                texts(records, "message_chunk").len() == texts(records, "user_prompt").len()
            })
            .await;
        let answer = *texts(&records, "message_chunk").last().unwrap();
        Ok(answer.strip_prefix("mode=").unwrap().to_string())
    }

    async fn sent(&self, chat: &SessionId) -> usize {
        let records = self.host.log_until(chat, |_| true).await;
        texts(&records, "user_prompt").len()
    }

    fn asks(&self, id: &str) -> Option<Asks> {
        self.store.view().asks.members.get(id).cloned()
    }

    async fn stop_agents(&self) {
        for agent in self.host.acp.list_agents() {
            let _ = self.host.acp.kill(&agent).await;
        }
    }

    /// Put `chat` on a new agent the way an account move does.
    async fn move_account(&self, chat: &SessionId) {
        let old = self.agent(chat).await;
        let moving = self.host.acp.begin_host_move(chat).await;
        let moved = relaunch(&self.host.acp, &moving, chat, Some(&old), "claude-limit").await;
        assert!(matches!(moved, Ok(Relaunch::Done(new)) if new != old));
    }
}

fn ask_for_mode(
    agent: &AgentId,
    chat: &SessionId,
    turn: &str,
    origin: TurnOrigin,
) -> PromptTurnRequest {
    let blocks = vec![ContentBlock::Text(TextContent::new("mode"))];
    PromptTurnRequest {
        agent_id: agent.clone(),
        session_id: chat.clone(),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some(turn.to_string()),
        origin,
    }
}

/// Only Claude has these two modes in the tests, and only it loses its hooks.
fn asks(level: AskLevel, mode: &str) -> Option<Asks> {
    let is_claude = matches!(mode, "default" | "acceptEdits");
    Some(Asks {
        level,
        mode: mode.to_string(),
        read_only: false,
        hooks_off: is_claude && level != AskLevel::Never,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_runs_in_an_asking_mode_from_its_first_turn_and_after_an_account_move() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let chat = crew.hire("asking-first", CLAUDE_LIKE, |_| {}).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.asks("asking-first"), asks(AskLevel::Some, "default"));

    crew.move_account(&chat).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    crew.stop_agents().await;
}

/// The chat is one from before the host set the mode: its record names a mode
/// that never asks, and a reopen puts it back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_recorded_in_a_looser_mode_asks_after_a_reopen() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-reopen";
    let allow = |member: &mut CrewMember| member.approvals = SubagentApprovals::AllowAll;
    let chat = crew.hire(id, CLAUDE_LIKE, allow).await;
    // "Just do it" leaves the agent as it starts.
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
    assert_eq!(crew.asks(id), None);

    crew.stop_agents().await;
    crew.set(id, |member| member.approvals = SubagentApprovals::Ask);
    let reopened = owner_for_send(&crew.host.acp, &chat).await.unwrap();
    let saved = crew.host.persistence.current_mode_id(&chat.0).await;
    assert_eq!(saved.as_deref(), Some("bypassPermissions"));
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.agent(&chat).await, reopened);

    crew.stop_agents().await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_switch_between_the_two_settings_holds_from_the_next_turn() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-switch";
    let allow = |member: &mut CrewMember| member.approvals = SubagentApprovals::AllowAll;
    let chat = crew.hire(id, CLAUDE_LIKE, allow).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");

    crew.set(id, |member| member.approvals = SubagentApprovals::Ask);
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");

    // The chat gets its earlier mode back, also from a host that restarted in
    // between.
    let data = tempfile::tempdir().unwrap();
    let saved = crew.store.asking.modes.get(&chat.0).unwrap();
    assert_eq!(saved.before.as_deref(), Some("bypassPermissions"));
    ChatModes::open(data.path(), &HashSet::new()).put(&chat.0, saved.clone());
    let again = ChatModes::open(data.path(), &HashSet::from([chat.0.as_str()]));
    assert_eq!(again.get(&chat.0), Some(saved));

    crew.set(id, allow);
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
    // From here on it is the user's to change again.
    crew.pick(&chat, "acceptEdits").await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "acceptEdits");
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mode_chosen_for_the_member_stays_and_a_stricter_one_picked_in_the_chat_too() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-chosen";
    let choose = |member: &mut CrewMember| member.brain.mode = Some("acceptEdits".into());
    let chat = crew.hire(id, CLAUDE_LIKE, choose).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "acceptEdits");
    assert_eq!(crew.asks(id), asks(AskLevel::Some, "acceptEdits"));
    crew.move_account(&chat).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "acceptEdits");

    for (picked, runs) in [("dontAsk", "dontAsk"), ("bypassPermissions", "acceptEdits")] {
        crew.pick(&chat, picked).await;
        assert_eq!(crew.turn(&chat).await.unwrap(), runs, "after {picked}");
    }

    // Another choice reaches the open chat.
    crew.set(id, |member| member.brain.mode = Some("default".into()));
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    crew.stop_agents().await;
}

/// "Ask me first" wins over the mode chosen for the member, which stays saved
/// and counts again on "Just do it".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chosen_mode_that_never_asks_counts_only_on_just_do_it() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-overrules";
    let choose = |member: &mut CrewMember| member.brain.mode = Some("bypassPermissions".into());
    let modes = "default;default,acceptEdits,dontAsk,bypassPermissions";
    let chat = crew.hire(id, modes, choose).await;
    assert_eq!(crew.asks(id), asks(AskLevel::Some, "default"));
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    crew.move_account(&chat).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.asks(id), asks(AskLevel::Some, "default"));

    crew.set(id, |member| {
        assert_eq!(member.brain.mode.as_deref(), Some("bypassPermissions"));
        member.approvals = SubagentApprovals::AllowAll;
    });
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
    crew.set(id, |member| member.approvals = SubagentApprovals::Ask);
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    crew.stop_agents().await;
}

fn just_does_it(member: &mut CrewMember) {
    member.approvals = SubagentApprovals::AllowAll;
    member.brain.mode = Some("bypassPermissions".into());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_turn_asks_and_the_members_own_mode_comes_back() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-in-group";
    let chat = crew.hire(id, CLAUDE_LIKE, just_does_it).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
    assert_eq!(crew.group_turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");

    crew.move_account(&chat).await;
    assert_eq!(crew.group_turn(&chat).await.unwrap(), "default");
    crew.stop_agents().await;
    // The chat reopens in the mode its agent starts in.
    assert_eq!(crew.group_turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");

    // What someone picked in the chat comes back too.
    crew.pick(&chat, "acceptEdits").await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "acceptEdits");
    assert_eq!(crew.group_turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.turn(&chat).await.unwrap(), "acceptEdits");
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_whose_mode_does_not_come_back_stays_in_the_asking_one_and_the_view_says_so() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-stuck";
    let hold = Hold::in_dir(crew.host.state().as_path());
    let path = hold.0.to_string_lossy().to_string();
    let env = [
        ("MOCK_MODES", CLAUDE_LIKE),
        ("MOCK_SET_MODE_HOLD", path.as_str()),
    ];
    crew.set(id, just_does_it);
    let chat = crew.open(id, &env).await;
    let not_set = || crew.store.view().asks.own_mode_not_set.get(id).cloned();
    assert_eq!(crew.group_turn(&chat).await.unwrap(), "default");
    assert_eq!(not_set(), None);

    // It refuses the switch, or takes it and stays where it is.
    for fault in ["fail", "stay"] {
        std::fs::write(hold.beside(fault), "").unwrap();
        for _ in 0..2 {
            assert_eq!(crew.turn(&chat).await.unwrap(), "default", "{fault}");
            let stuck = NotSet {
                mode: Some("default".into()),
                wanted: "bypassPermissions".into(),
            };
            assert_eq!(not_set(), Some(stuck), "{fault}");
        }
        // One that asks now no longer wants that mode.
        crew.set(id, |member| member.approvals = SubagentApprovals::Ask);
        assert_eq!(not_set(), None, "{fault}");
        crew.set(id, just_does_it);
        std::fs::remove_file(hold.beside(fault)).unwrap();
        assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
        assert_eq!(not_set(), None, "{fault}");
        assert_eq!(crew.group_turn(&chat).await.unwrap(), "default");
    }
    crew.stop_agents().await;
}

/// The own turn runs, in the mode of the group's turn before it.
#[tokio::test]
async fn an_own_turn_whose_modes_cannot_be_read_is_shown() {
    let id = "asking-unread";
    let (store, chat) = member_in(id, &["default", "bypassPermissions"]);
    let mut member = store.state().member(id).unwrap().clone();
    just_does_it(&mut member);
    store.upsert_member(member.clone(), None).unwrap();
    let (acp, _relay, _notices) = host_that_notices();
    let agent = AgentId("asking-unread-agent".into());
    let own_turn = || {
        let turn = Turn {
            needs: Needs::Own { asks: false },
            asks_for: None,
            opened: false,
        };
        let modes = Err(CannotAskWhy::Unreadable);
        store.prepare_chat(&acp, &member, &agent, &chat, modes, turn)
    };
    let not_set = || store.view().asks.own_mode_not_set.get(id).cloned();
    own_turn().await.unwrap();
    assert_eq!(not_set(), None, "nothing is known to be missing");

    let after_a_group = ChatMode {
        set: Some("default".into()),
        before: Some("bypassPermissions".into()),
        chosen: Some("bypassPermissions".into()),
        start: None,
    };
    store.asking.modes.put(&chat.0, after_a_group);
    own_turn().await.unwrap();
    let missing = NotSet {
        mode: Some("default".into()),
        wanted: "bypassPermissions".into(),
    };
    assert_eq!(not_set(), Some(missing));
}

/// A group's turn runs in the mode that asks most. Work nobody asked for does
/// not run in one that is not known to ask about everything.
#[tokio::test]
async fn work_a_member_began_alone_needs_a_mode_that_is_known_to_ask() {
    let id = "asking-alone";
    let (store, chat) = member_in(id, &["default"]);
    let member = store.state().member(id).unwrap().clone();
    let (acp, _relay, _notices) = host_that_notices();
    let agent = AgentId("asking-alone-agent".into());
    acp.install_approval_test_agent(agent.clone(), &chat.0);
    let runs = async |of: &str, modes: &[&str], asks_for: AsksFor| {
        let offered: Vec<_> = modes.iter().map(|mode| json!({ "id": mode })).collect();
        let modes = json!({ "currentModeId": modes.first(), "availableModes": offered });
        let modes = Modes::read(of, Some(&modes), None);
        let turn = Turn {
            needs: Needs::AskingGroup,
            asks_for: Some(asks_for),
            opened: false,
        };
        let ready = store.prepare_chat(&acp, &member, &agent, &chat, Ok(modes), turn);
        ready.await.map_err(|refusal| refusal.why)
    };
    let group = || AsksFor::Group("Launch".into());
    let cases: [(&str, &[&str], bool); 6] = [
        ("claude-acp", &["default", "acceptEdits"], true),
        ("claude-acp", &["acceptEdits"], false),
        ("claude-acp", &["house-rules"], false),
        ("claude-acp", &[], false),
        // The host does not know the agent, and a name proves nothing.
        ("house-agent", &["ask"], false),
        ("house-agent", &["default"], false),
    ];
    for (of, modes, is_known) in cases {
        assert_eq!(runs(of, modes, group()).await, Ok(()), "{of} {modes:?}");
        let alone = runs(of, modes, AsksFor::Alone).await;
        let wanted = is_known.then_some(()).ok_or(CannotAskWhy::NotKnownToAsk);
        assert_eq!(alone, wanted, "{of} {modes:?}");
    }
}

/// Two turns at the same moment, while the agent takes its time to switch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_and_an_own_turn_at_the_same_moment_do_not_swap_modes() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-both";
    let hold = Hold::in_dir(crew.host.state().as_path());
    let path = hold.0.to_string_lossy().to_string();
    let env = [
        ("MOCK_MODES", CLAUDE_LIKE),
        ("MOCK_SET_MODE_HOLD", path.as_str()),
    ];
    crew.set(id, just_does_it);
    let chat = crew.open(id, &env).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");

    for (first, second, mode) in [
        ("crew", "client-turn", "default"),
        ("client-turn", "crew", "bypassPermissions"),
    ] {
        hold.begin();
        let late = async {
            hold.waits().await;
            let late = crew.turn_as(&chat, second).await;
            hold.end();
            late
        };
        let (first, late) = tokio::join!(crew.turn_as(&chat, first), late);
        assert_eq!(first.unwrap(), mode);
        assert!(
            matches!(late, Err(PromptTurnError::Busy { .. })),
            "{late:?}"
        );
    }
    assert_eq!(crew.group_turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_whose_mode_cannot_be_set_is_not_sent() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let env = [("MOCK_MODES", CLAUDE_LIKE), ("MOCK_SET_MODE_FAIL", "1")];
    crew.set("asking-fails", |_| {});
    let chat = crew.open("asking-fails", &env).await;
    // The claim is given back: the second try is refused for the same reason.
    for _ in 0..2 {
        match crew.turn(&chat).await {
            Err(PromptTurnError::CannotAsk(refusal)) => {
                assert_eq!(refusal.why, CannotAskWhy::NotSet("default".into()));
                assert_eq!(refusal.member, "Member asking-fails");
            }
            other => panic!("the turn was not refused: {other:?}"),
        }
    }
    assert_eq!(crew.sent(&chat).await, 0);

    let chat = crew
        .hire("asking-never", "yolo;yolo,bypassPermissions", |_| {})
        .await;
    let error = crew.turn(&chat).await.unwrap_err();
    assert_eq!(error.kind(), "cannot_ask");
    let message = error.into_message();
    assert!(message.starts_with("CREW_CANNOT_ASK_FIRST: Member asking-never has to ask first"));
    assert_eq!(crew.sent(&chat).await, 0);
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_asks_for_some_things_runs_and_one_without_modes_is_not_judged() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    // Before a chat exists, the view says what the agent is known to do.
    crew.set("asking-partly", |_| {});
    assert_eq!(crew.asks("asking-partly"), asks(AskLevel::Some, "default"));
    let modes = "bypassPermissions;bypassPermissions,agent,acceptEdits";
    let chat = crew.hire("asking-partly", modes, |_| {}).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "acceptEdits");
    assert_eq!(
        crew.asks("asking-partly"),
        asks(AskLevel::Some, "acceptEdits")
    );

    let chat = crew.hire("asking-modeless", "", |_| {}).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "");
    assert_eq!(crew.asks("asking-modeless"), None);
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mode_that_is_a_config_option_is_set_as_one() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    crew.set("asking-option", |member| {
        member.brain.agent_id = "acp-registry:codex-acp".into()
    });
    let env = [
        ("MOCK_MODES", "agent;read-only,agent,agent-full-access"),
        ("MOCK_MODE_OPTION", "1"),
    ];
    let chat = crew.open("asking-option", &env).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "read-only");
    crew.move_account(&chat).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "read-only");
    crew.stop_agents().await;
}

#[test]
fn the_view_names_what_an_unset_member_gets_on_each_agent() {
    let view = Asking::default().view(&CrewState::default());
    let agents = serde_json::to_value(&view.agents).unwrap();
    assert_eq!(
        agents,
        json!({
            "antigravity-acp": { "level": "some", "mode": "default" },
            "claude-acp": { "level": "some", "mode": "default", "hooksOff": true },
            "cline": { "level": "some", "mode": "act" },
            "codex-acp": { "level": "first", "mode": "read-only" },
            "cursor": { "level": "some", "mode": "ask" },
            "devin": { "level": "some", "mode": "ask" },
            "goose": { "level": "first", "mode": "approve" },
            "grok-build": { "level": "first", "mode": "default" },
            "kilo": { "level": "first", "mode": "ask", "readOnly": true },
            "nca": { "level": "first", "mode": "plan", "readOnly": true },
            "opencode": { "level": "first", "mode": "troupe-ask" },
            "pi-acp": { "level": "some", "mode": "default" },
        })
    );
}

#[test]
fn the_view_says_what_a_chosen_mode_does_and_never_guesses_that_it_asks() {
    let mut member = test_member("asking-chooses");
    let mut asks_on = |agent: &str, mode: Option<&str>| {
        member.brain.agent_id = agent.into();
        member.brain.mode = mode.map(str::to_string);
        asks_of(&member, None, may_ask)
    };
    assert!(asks_on("kilo", None).unwrap().read_only);
    // Only Cursor itself says that it changes nothing there.
    assert_eq!(asks_on("cursor", None), asks(AskLevel::Some, "ask"));
    assert_eq!(
        asks_on("cursor", Some("agent")),
        asks(AskLevel::Some, "agent")
    );
    assert_eq!(
        asks_on("opencode", Some("plan")),
        asks(AskLevel::First, "troupe-ask")
    );
    assert_eq!(
        asks_on("goose", Some("auto")),
        asks(AskLevel::First, "approve")
    );
    assert_eq!(asks_on("claude-acp", Some("plan")), None);
    assert_eq!(asks_on("github-copilot-cli", None), None);
    // An agent the host knows nothing about but the names of its modes.
    for mode in ["default", "plan", "ask", "yolo"] {
        assert_eq!(asks_on("someone", Some(mode)), None, "{mode}");
    }
}

/// Only a mode that asks about everything counts in a group, and a member that
/// cannot be judged is left out.
#[test]
fn the_view_says_how_much_each_member_asks_in_an_asking_group() {
    let member = |id: &str, agent: &str, mode: Option<&str>| {
        let mut member = test_member(id);
        member.brain.agent_id = agent.into();
        member.brain.mode = mode.map(str::to_string);
        member.approvals = SubagentApprovals::AllowAll;
        member
    };
    let ids = ["claude", "codex", "cursor", "kilo", "opencode", "other"];
    let group = |id: &str, approvals: &str| -> CrewGroup {
        let group = json!({ "id": id, "name": id, "members": ids, "approvals": approvals });
        serde_json::from_value(group).unwrap()
    };
    let state = CrewState {
        members: vec![
            member("claude", "claude-acp", Some("acceptEdits")),
            member("codex", "codex-acp", Some("agent-full-access")),
            member("cursor", "cursor", Some("agent")),
            member("kilo", "kilo", None),
            member("opencode", "opencode", Some("plan")),
            member("other", "someone", Some("default")),
        ],
        groups: vec![group("asks", "ask"), group("acts", "allowAll")],
        ..CrewState::default()
    };
    let view = serde_json::to_value(Asking::default().view(&state)).unwrap();
    assert_eq!(view["members"], json!({}));
    assert_eq!(view.get("ownModeNotSet"), None);
    assert_eq!(
        view["groups"],
        json!({ "asks": {
            "claude": { "level": "some", "mode": "default", "hooksOff": true },
            "codex": { "level": "first", "mode": "read-only" },
            "cursor": { "level": "some", "mode": "ask", "readOnly": true },
            "kilo": { "level": "first", "mode": "ask", "readOnly": true },
            "opencode": { "level": "first", "mode": "troupe-ask" },
        } })
    );
}

/// A member has a chat of its own and one for its group. What the host saw in
/// one of them says nothing about the other.
#[test]
fn what_a_member_does_for_a_group_does_not_change_what_its_own_chat_says() {
    let mut ana = test_member("ana");
    ana.created_at = 7;
    ana.chat_id = Some("own".into());
    let shop: CrewGroup =
        serde_json::from_value(json!({ "id": "shop", "name": "Shop", "members": ["ana"] }))
            .unwrap();
    let mut state = CrewState {
        members: vec![ana],
        groups: vec![shop],
        ..CrewState::default()
    };
    let asking = Asking::default();
    let saw = |chat: &str, for_group: bool, mode: &str| {
        let asks = asks(AskLevel::Some, mode);
        let seen = Seen { chosen: None, asks };
        asking.note(chat, for_group, seen);
    };
    let modes = |state: &CrewState| {
        let view = asking.view(state);
        let own = view.members["ana"].mode.clone();
        (own, view.groups["shop"]["ana"].mode.clone())
    };
    saw("own", false, "own-turn");
    saw("own", true, "group-turn");
    let seen = |own: &str, group: &str| (own.to_string(), group.to_string());
    let before = modes(&state);
    assert_eq!(before.0, "own-turn");
    assert_ne!(before.1, "group-turn", "its own chat is not the group's");

    state.place_chats.push(crate::crew::place::PlaceChat {
        chat_id: "for-shop".into(),
        member_id: "ana".into(),
        hire: 7,
        place: Place::Group { id: "shop".into() },
        opened_at: 1,
        ended_at: None,
        gone: false,
        new_topic: false,
    });
    saw("for-shop", true, "shop-turn");
    assert_eq!(modes(&state), seen("own-turn", "shop-turn"));
    asking.forget("for-shop");
    assert_eq!(modes(&state), before);

    state.members[0].approvals = SubagentApprovals::AllowAll;
    let not_set = |mode: &str| NotSet {
        mode: None,
        wanted: mode.to_string(),
    };
    asking.note_not_set("for-shop", Some(not_set("plan")));
    asking.note_hooks("for-shop", true);
    let view = asking.view(&state);
    assert!(view.own_mode_not_set.is_empty() && view.hooks_still_off.is_empty());
    asking.note_not_set("own", Some(not_set("edit")));
    asking.note_hooks("own", true);
    let view = asking.view(&state);
    assert_eq!(view.own_mode_not_set["ana"], not_set("edit"));
    assert_eq!(view.hooks_still_off, ["ana"]);
}

/// An OpenCode without the mode that Troupe adds, such as an old one, asks about
/// no command in any mode, so the member does not run, also
/// when one is chosen: a hire may have copied it from a sub-agent profile.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_on_an_agent_that_never_asks_does_not_run() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-opencode";
    let opencode = |member: &mut CrewMember| member.brain.agent_id = "opencode".into();
    let chat = crew.hire(id, "build;build,plan,review", opencode).await;
    for chosen in [None, Some("plan"), Some("build"), Some("review")] {
        crew.set(id, |member| member.brain.mode = chosen.map(str::to_string));
        match crew.turn(&chat).await {
            Err(PromptTurnError::CannotAsk(refusal)) => {
                assert_eq!(refusal.why, CannotAskWhy::NoAskingMode, "{chosen:?}")
            }
            other => panic!("{chosen:?}: the turn was not refused: {other:?}"),
        }
        assert_eq!(crew.asks(id), asks(AskLevel::Never, "build"), "{chosen:?}");
    }
    assert_eq!(crew.sent(&chat).await, 0);

    crew.set(id, |member| {
        member.brain.mode = Some("plan".into());
        member.approvals = SubagentApprovals::AllowAll;
    });
    assert_eq!(crew.turn(&chat).await.unwrap(), "plan");
    crew.stop_agents().await;
}

/// The agent says yes to the switch and stays in the mode it had.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_stays_in_its_looser_mode_gets_no_prompt() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    for says in ["mode", "option"] {
        let env = [
            ("MOCK_MODES", CLAUDE_LIKE),
            ("MOCK_MODE_OPTION", "both"),
            ("MOCK_SET_MODE_STAY", says),
        ];
        let id = format!("asking-stays-by-{says}");
        crew.set(&id, |_| {});
        let chat = crew.open(&id, &env).await;
        match crew.turn(&chat).await {
            Err(PromptTurnError::CannotAsk(refusal)) => {
                assert_eq!(
                    refusal.why,
                    CannotAskWhy::NotSet("default".into()),
                    "{says}"
                )
            }
            other => panic!("{says}: the turn was not refused: {other:?}"),
        }
        assert_eq!(crew.sent(&chat).await, 0, "{says}");
    }

    // One that switches and leaves its option as it was did what it was asked.
    let env = [("MOCK_MODES", CLAUDE_LIKE), ("MOCK_MODE_OPTION", "both")];
    crew.set("asking-old-option", |_| {});
    let chat = crew.open("asking-old-option", &env).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    crew.stop_agents().await;
}

/// Factory Droid takes its mode as an option and answers without its options.
/// It says in an update that it stayed where it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_answers_an_option_with_nothing_is_checked_too() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let env = [
        ("MOCK_MODES", CLAUDE_LIKE),
        ("MOCK_MODE_OPTION", "1"),
        ("MOCK_SET_MODE_STAY", "option"),
    ];
    let id = "asking-droid";
    crew.set(id, |member| {
        member.brain.agent_id = "acp-registry:factory-droid".into();
    });
    let chat = crew.open(id, &env).await;
    match crew.turn(&chat).await {
        Err(PromptTurnError::CannotAsk(refusal)) => {
            assert_eq!(refusal.why, CannotAskWhy::NotSet("default".into()));
        }
        other => panic!("the turn was not refused: {other:?}"),
    }
    assert_eq!(crew.sent(&chat).await, 0);
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_that_turns_every_question_off_stops_the_turn_too() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let cline = |member: &mut CrewMember| member.brain.agent_id = "cline".into();
    let env = |value| [("MOCK_MODES", "act;act,plan"), ("MOCK_AUTO_APPROVE", value)];
    crew.set("asking-cline", cline);
    let chat = crew.open("asking-cline", &env("false")).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "act");
    assert_eq!(crew.asks("asking-cline"), asks(AskLevel::Some, "act"));

    let id = "asking-cline-auto";
    crew.set(id, cline);
    let chat = crew.open(id, &env("true")).await;
    let error = crew.turn(&chat).await.unwrap_err().into_message();
    assert!(error.contains("the option auto_approve"), "{error}");
    assert_eq!(crew.sent(&chat).await, 0);
    // Choosing it for the member does not help either.
    crew.set(id, |member| {
        let on = ("auto_approve".to_string(), "true".to_string());
        member.brain.config_options.extend([on]);
    });
    let error = crew.turn(&chat).await.unwrap_err().into_message();
    assert!(error.contains("the option auto_approve"), "{error}");
    assert_eq!(crew.asks(id), asks(AskLevel::Never, "act"));
    crew.set(id, |member| member.approvals = SubagentApprovals::AllowAll);
    assert_eq!(crew.turn(&chat).await.unwrap(), "act");
    crew.stop_agents().await;
}

/// The option was off before the turn. The agent turns it on when the host
/// sets the mode.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_that_comes_on_with_the_switch_stops_the_turn() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-comes-on";
    crew.set(id, |member| {
        member.brain.agent_id = "cline".into();
        member.approvals = SubagentApprovals::AllowAll;
    });
    let env = [
        ("MOCK_MODES", "act;act,plan"),
        ("MOCK_AUTO_APPROVE", "false"),
        ("MOCK_SWITCH_APPROVES", "1"),
    ];
    let chat = crew.open(id, &env).await;
    crew.set(id, |member| member.approvals = SubagentApprovals::Ask);
    match crew.turn(&chat).await {
        Err(PromptTurnError::CannotAsk(refusal)) => {
            let option = "auto_approve".to_string();
            assert_eq!(refusal.why, CannotAskWhy::OptionNeverAsks(option));
        }
        other => panic!("the turn was not refused: {other:?}"),
    }
    assert_eq!(crew.sent(&chat).await, 0);
    crew.stop_agents().await;
}

/// Factory Droid answers a new value for an option without its options. The
/// record of the chat has the value all the same, also when the agent named no
/// options for the chat it reopened.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_answered_with_nothing_is_in_the_record_of_the_chat() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-droid-option";
    crew.set(id, |member| {
        member.brain.agent_id = "acp-registry:factory-droid".into();
    });
    let env = [
        ("MOCK_MODES", "default;default,plan"),
        ("MOCK_AUTO_APPROVE", "false"),
        ("MOCK_OPTION_ACK", "bare"),
        ("MOCK_RESUME_BARE", "1"),
    ];
    let chat = crew.open(id, &env).await;
    let set = async |value: &str| {
        let agent = owner_for_send(&crew.host.acp, &chat).await.unwrap();
        let (acp, option) = (&crew.host.acp, "auto_approve".to_string());
        let text = ConfigOptionValue::Text(value.into());
        acp.set_config_option(&agent, chat.clone(), option, text)
            .await
            .unwrap();
        crew.host.persistence.flush_session(&chat.0).await.unwrap();
        let saved = crew.host.persistence.last_controls_async(&chat.0).await;
        let options = saved.unwrap().unwrap().config_options.unwrap();
        assert_eq!(options[0]["name"], "Auto-approve");
        options[0]["currentValue"].clone()
    };
    for reopened in [false, true] {
        if reopened {
            crew.stop_agents().await;
        }
        assert_eq!(set("true").await, "true", "{reopened}");
        let sent = crew.sent(&chat).await;
        let error = crew.turn(&chat).await.unwrap_err().into_message();
        assert!(error.contains("the option auto_approve"), "{error}");
        assert_eq!(crew.sent(&chat).await, sent, "{reopened}");
        assert_eq!(set("false").await, "false", "{reopened}");
        assert_eq!(crew.turn(&chat).await.unwrap(), "default", "{reopened}");
    }
    crew.stop_agents().await;
}

/// The host does not take the member's mode for the one the chat is in when
/// the agent refused it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mode_the_agent_refused_for_a_new_chat_is_shown_and_tried_again() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-refused-at-start";
    let hold = Hold::in_dir(crew.host.state().as_path());
    let path = hold.0.to_string_lossy().to_string();
    let env = [
        (
            "MOCK_MODES",
            "default;default,acceptEdits,bypassPermissions",
        ),
        ("MOCK_SET_MODE_HOLD", path.as_str()),
    ];
    crew.set(id, just_does_it);
    std::fs::write(hold.beside("fail"), "").unwrap();
    let chat = crew.open(id, &env).await;
    let not_set = || crew.store.view().asks.own_mode_not_set.get(id).cloned();
    let refused = NotSet {
        mode: Some("default".into()),
        wanted: "bypassPermissions".into(),
    };
    assert_eq!(not_set(), Some(refused.clone()));
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    assert_eq!(not_set(), Some(refused));

    std::fs::remove_file(hold.beside("fail")).unwrap();
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
    assert_eq!(not_set(), None);
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goose_member_is_put_in_the_mode_that_approves_each_call() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-goose";
    let goose = |member: &mut CrewMember| member.brain.agent_id = "acp-registry:goose".into();
    let modes = "auto;auto,approve,smart_approve,chat";
    let chat = crew.hire(id, modes, goose).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "approve");
    assert_eq!(crew.turn(&chat).await.unwrap(), "approve");
    assert_eq!(crew.asks(id), asks(AskLevel::First, "approve"));
    crew.stop_agents().await;
}

/// The agent goes to another mode that asks as much as the one asked for. That
/// is the host's doing, not a pick of a person.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_members_own_mode_comes_back_from_another_asking_one_too() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-goose-chats";
    crew.set(id, |member| {
        member.brain.agent_id = "acp-registry:goose".into();
        member.approvals = SubagentApprovals::AllowAll;
    });
    let env = [
        ("MOCK_MODES", "auto;auto,approve,smart_approve,chat"),
        ("MOCK_SET_MODE_AS", "approve=chat"),
    ];
    let chat = crew.open(id, &env).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "auto");
    for _ in 0..2 {
        assert_eq!(crew.group_turn(&chat).await.unwrap(), "chat");
        assert_eq!(crew.group_turn(&chat).await.unwrap(), "chat");
        assert_eq!(crew.turn(&chat).await.unwrap(), "auto");
    }
    let not_set = crew.store.view().asks.own_mode_not_set;
    assert_eq!(not_set.get(id), None);
    crew.stop_agents().await;
}

/// The host waits for a file to go before it lets the agent switch.
struct Hold(std::path::PathBuf);

impl Hold {
    fn in_dir(dir: &std::path::Path) -> Self {
        Self(dir.join("hold"))
    }

    fn beside(&self, ending: &str) -> std::path::PathBuf {
        self.0.with_extension(ending)
    }

    fn begin(&self) {
        std::fs::write(&self.0, "").unwrap();
    }

    /// The agent was asked to switch and does not answer yet.
    async fn waits(&self) {
        let seen = self.beside("seen");
        let began = std::time::Instant::now();
        while !seen.exists() {
            assert!(began.elapsed() < SET_LIMIT, "no switch was asked for");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        std::fs::remove_file(seen).unwrap();
    }

    fn end(&self) {
        std::fs::remove_file(&self.0).unwrap();
    }
}

/// The agent owes the answer to the host's switch when someone sets the mode
/// by its option, which it answers first and tells in no update.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_that_loosens_the_mode_while_it_is_set_stops_the_turn() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let hold = Hold::in_dir(crew.host.state().as_path());
    let path = hold.0.to_string_lossy().to_string();
    let env = [
        ("MOCK_MODES", CLAUDE_LIKE),
        ("MOCK_MODE_OPTION", "both"),
        ("MOCK_SET_MODE_HOLD", path.as_str()),
    ];
    let id = "asking-overtaken";
    crew.set(id, |_| {});
    let chat = crew.open(id, &env).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");

    std::fs::write(hold.beside("late"), "").unwrap();
    let agent = crew.agent(&chat).await;
    let loosens = async {
        hold.waits().await;
        let value = ConfigOptionValue::Text("bypassPermissions".into());
        let acp = &crew.host.acp;
        let set = acp.set_config_option(&agent, chat.clone(), "mode".into(), value);
        set.await.unwrap();
    };
    match tokio::join!(crew.turn(&chat), loosens).0 {
        Err(PromptTurnError::CannotAsk(refusal)) => {
            assert_eq!(refusal.why, CannotAskWhy::NotSet("default".into()));
        }
        other => panic!("the turn was not refused: {other:?}"),
    }
    assert_eq!(crew.sent(&chat).await, 1);
    std::fs::remove_file(hold.beside("late")).unwrap();
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_while_the_mode_is_set_means_no_prompt_goes_out() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let hold = Hold::in_dir(crew.host.state().as_path());
    let path = hold.0.to_string_lossy().to_string();
    let env = [
        ("MOCK_MODES", CLAUDE_LIKE),
        ("MOCK_SET_MODE_HOLD", path.as_str()),
    ];
    crew.set("asking-stopped", |_| {});
    let chat = crew.open("asking-stopped", &env).await;
    let agent = crew.agent(&chat).await;

    hold.begin();
    let stop = async {
        hold.waits().await;
        crew.host.acp.cancel_prompt(&agent, chat.clone()).await
    };
    let (turn, stopped) = tokio::join!(crew.turn(&chat), stop);
    stopped.unwrap();
    assert!(matches!(turn, Err(PromptTurnError::Stopped)), "{turn:?}");
    hold.end();
    assert_eq!(crew.sent(&chat).await, 0);
    // The chat is free, and the Stop was for that turn only.
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.sent(&chat).await, 1);
    crew.stop_agents().await;
}

/// The connection drops while the mode is set, and the client asks for the
/// same turn again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resend_hears_that_the_first_try_was_refused() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let hold = Hold::in_dir(crew.host.state().as_path());
    let path = hold.0.to_string_lossy().to_string();
    let env = [
        ("MOCK_MODES", CLAUDE_LIKE),
        ("MOCK_SET_MODE_HOLD", path.as_str()),
    ];
    crew.set("asking-resent", |_| {});
    let chat = crew.open("asking-resent", &env).await;
    let agent = crew.agent(&chat).await;
    let send = || {
        let (acp, relay) = (crew.host.acp.clone(), crew.host.relay.clone());
        let request = ask_for_mode(&agent, &chat, "client-turn-resent", TurnOrigin::User);
        tokio::spawn(async move { run_prompt_turn(&acp, &relay, request).await })
    };

    hold.begin();
    let first = send();
    hold.waits().await;
    first.abort();
    let second = send();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!second.is_finished(), "the first try is not over");
    std::fs::write(hold.beside("fail"), "").unwrap();
    hold.end();
    let refused = second.await.unwrap();
    assert!(
        matches!(refused, Err(PromptTurnError::CannotAsk(_))),
        "{refused:?}"
    );
    assert_eq!(crew.sent(&chat).await, 0);

    std::fs::remove_file(hold.beside("fail")).unwrap();
    assert!(send().await.unwrap().is_ok(), "the turn can be sent again");
    crew.stop_agents().await;
}

/// The error notices the chats got.
#[derive(Default)]
struct Notices(Mutex<Vec<(Option<String>, String)>>);

impl EventSink for Notices {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == crate::acp::events::EVENT_AGENT_ERROR {
            let message = event.payload["message"].as_str().unwrap_or_default();
            let notice = (event.sid.clone(), message.to_string());
            self.0.lock().push(notice);
        }
    }
}

impl Notices {
    /// The chats got one notice, for `chat`, that begins with `words`.
    fn are_one(&self, chat: &SessionId, words: &str) {
        let told = self.0.lock();
        let [(sid, message)] = told.as_slice() else {
            panic!("one notice, not {told:?}");
        };
        assert_eq!(sid.as_ref(), Some(&chat.0));
        assert!(message.starts_with(words), "{message}");
    }
}

/// A member with a home chat in the first of `modes`, on a host that keeps no
/// history.
fn member_in(id: &str, modes: &[&str]) -> (Arc<CrewStore>, SessionId) {
    let store = installed_for_test();
    let view = store.upsert_member(test_member(id), None).unwrap();
    let hire = view.state.member(id).unwrap().created_at;
    let member = crate::crew::MemberId::parse(id).unwrap();
    let chat = SessionId(format!("{id}-chat"));
    store.set_member_chat(&member, hire, Some(&chat.0)).unwrap();
    let offered: Vec<_> = modes.iter().map(|mode| json!({ "id": mode })).collect();
    let modes = json!({ "currentModeId": modes[0], "availableModes": offered });
    let modes = Modes::read("claude-acp", Some(&modes), None);
    store.asking.opened.lock().insert(chat.0.clone(), modes);
    (store, chat)
}

fn host_that_notices() -> (Arc<AcpManager>, Arc<WsRelaySink>, Arc<Notices>) {
    let notices = Arc::new(Notices::default());
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone(), notices.clone()]));
    (acp, relay, notices)
}

/// The user edited a draft of member `id` in `chat`; the edit is queued.
fn accept_edit(store: &CrewStore, id: &str, chat: &SessionId) {
    let request = ApprovalRequest {
        request_id: id.into(),
        agent_id: "agent-gone".into(),
        session_id: chat.0.clone(),
        turn_id: None,
        member_id: Some(id.into()),
        created_at: 1,
        tool_call_id: "draft".into(),
        kind: None,
        title: "Draft".into(),
        tool_name: None,
        mcp_server: None,
        options: vec![json!({ "kind": "reject_once", "optionId": "no" })],
        preview: String::new(),
        draft: None,
        always_asks: None,
        rule_id: None,
        beyond_offer: false,
        found: Default::default(),
        unseen: None,
        state: RequestState::Pending,
        answer: None,
        resolved_at: None,
    };
    store.requests.insert(request).unwrap();
    let no = Some("no".to_string());
    store.requests.answer(id, no, None, Some("Hi")).unwrap();
    assert_eq!(follow_up(store, id), "queued");
}

/// Wait until the edit of `id` is given up, and for as long as several more
/// tries of a queued one would take.
async fn edit_is_given_up(store: &CrewStore, id: &str) {
    edit_is_settled(store, id).await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(follow_up(store, id), "not_delivered");
}

async fn edit_is_settled(store: &CrewStore, id: &str) {
    let began = std::time::Instant::now();
    while follow_up(store, id) == "queued" {
        assert!(began.elapsed() < Duration::from_secs(10), "still queued");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn follow_up(store: &CrewStore, id: &str) -> serde_json::Value {
    let view = store.requests.view();
    let requests = view["requests"].as_array().unwrap();
    let request = requests.iter().find(|r| r["requestId"] == id).unwrap();
    request["answer"]["followUp"].clone()
}

/// A client that sent the turn itself gets the refusal as the reply, and so does
/// what sends the turn after an account limit: that tells the clients itself.
#[tokio::test]
async fn a_refusal_that_someone_waits_for_is_not_said_in_the_chat_too() {
    let (_store, chat) = member_in("asking-told", &["yolo"]);
    let (acp, relay, notices) = host_that_notices();
    let agent = AgentId("asking-told-agent".into());
    let prompts = acp.install_scripted_agent(agent.clone(), &chat.0, vec![]);

    let own = ask_for_mode(&agent, &chat, "own", TurnOrigin::User);
    let refused = run_prompt_turn(&acp, &relay, own).await;
    assert!(matches!(refused, Err(PromptTurnError::CannotAsk(_))));

    // This host does not know the work that the chat goes on with.
    let taken = send_notice(&acp, &relay, &agent, &chat, "Go on", "claude-limit", None).await;
    let Err(NotTaken::Refused(why)) = taken else {
        panic!("the turn was not refused: {taken:?}");
    };
    let words = "Troupe cannot tell which work this goes on with, so Member asking-told has to";
    assert!(why.starts_with(words), "{why}");
    assert!(notices.0.lock().is_empty());
    assert!(prompts.lock().is_empty());
}

/// Tried again, it would only be refused again, and a person can end this.
#[tokio::test]
async fn work_after_a_limit_does_not_wait_for_a_member_that_is_paused() {
    let id = "asking-paused";
    let (store, chat) = member_in(id, &["default"]);
    let mut member = store.state().member(id).cloned().unwrap();
    member.paused = true;
    store.upsert_member(member, None).unwrap();
    let (acp, relay, _notices) = host_that_notices();
    let agent = AgentId("asking-paused-agent".into());
    acp.install_scripted_agent(agent.clone(), &chat.0, vec![]);
    let taken = send_notice(&acp, &relay, &agent, &chat, "Go on", "claude-limit", None).await;
    let words = "Member asking-paused is paused. Resume Member asking-paused, then send a \
                 message to continue.";
    assert_eq!(taken, Err(NotTaken::Refused(words.to_string())));
}

/// An edited draft waits for a busy chat, but not for a member that cannot
/// ask: that ends it, and the chat says so once.
#[tokio::test]
async fn an_edit_of_a_member_that_cannot_ask_is_told_once() {
    let id = "asking-edit";
    let (store, chat) = member_in(id, &["yolo"]);
    let (acp, relay, notices) = host_that_notices();
    let agent = AgentId("asking-edit-agent".into());
    let prompts = acp.install_scripted_agent(agent, &chat.0, vec![]);
    accept_edit(&store, id, &chat);
    crate::crew::follow_up::queue_edit(&acp, &relay, &store, &chat.0);
    edit_is_given_up(&store, id).await;
    notices.are_one(&chat, "Member asking-edit has to ask first");
    assert!(prompts.lock().is_empty());
}

/// An agent that does not switch this time may do so later, so the edit waits
/// and the user does not have to type it again.
#[tokio::test]
async fn an_edit_waits_out_an_agent_that_does_not_switch_at_first() {
    let id = "asking-edit-late";
    let (store, chat) = member_in(id, &["bypassPermissions", "default"]);
    let (acp, relay, notices) = host_that_notices();
    let agent = AgentId("asking-edit-late-agent".into());
    let prompts = acp.install_agent_that_switches_late(agent, &chat.0, 3);
    accept_edit(&store, id, &chat);
    crate::crew::follow_up::queue_edit(&acp, &relay, &store, &chat.0);
    edit_is_settled(&store, id).await;
    assert_eq!(follow_up(&store, id), "delivered");
    assert_eq!(prompts.lock().len(), 1);
    notices.are_one(&chat, "Member asking-edit-late has to ask first");
    let told = notices.0.lock()[0].1.clone();
    assert!(told.contains("Troupe tries again."), "{told}");
}

/// Someone stops the chat while the host gets it ready for the edit.
#[tokio::test]
async fn a_stopped_edit_is_never_sent_again() {
    let id = "asking-edit-stopped";
    let (store, chat) = member_in(id, &["bypassPermissions", "default"]);
    let (acp, relay, notices) = host_that_notices();
    let agent = AgentId("asking-edit-stopped-agent".into());
    let (mut asked, prompts) = acp.install_agent_that_never_switches(agent.clone(), &chat.0);
    accept_edit(&store, id, &chat);
    crate::crew::follow_up::queue_edit(&acp, &relay, &store, &chat.0);
    let mode = tokio::time::timeout(Duration::from_secs(5), asked.recv()).await;
    assert_eq!(mode.unwrap().as_deref(), Some("default"));
    acp.cancel_prompt(&agent, chat.clone()).await.unwrap();
    edit_is_given_up(&store, id).await;
    assert!(asked.try_recv().is_err(), "it was tried again");
    assert_eq!(*prompts.lock(), 0);
    notices.are_one(&chat, PromptTurnError::STOPPED_MESSAGE);
}

/// The user refused what member `id` asked in `chat` and wants it looked at
/// again.
fn wants_another_look(store: &CrewStore, id: &str, chat: &SessionId) {
    let request = json!({
        "requestId": id, "agentId": "agent-gone", "sessionId": chat.0, "memberId": id,
        "createdAt": 1, "toolCallId": "call", "title": "Send email", "preview": "",
        "options": [{ "kind": "reject_once", "optionId": "no" }], "state": "pending",
    });
    let mut request: ApprovalRequest = serde_json::from_value(request).unwrap();
    request.found = crate::crew::check::one_to_check();
    store.requests.insert(request).unwrap();
    store.requests.look_again(id).unwrap();
    store.answered(id, Some("no".into())).unwrap();
}

/// A pause holds back what the crew starts by itself, and this is a person's
/// press.
#[tokio::test]
async fn a_paused_member_looks_again_and_one_that_was_let_go_does_not() {
    let id = "asking-look-paused";
    let (store, chat) = member_in(id, &["default"]);
    let mut member = store.state().member(id).cloned().unwrap();
    member.paused = true;
    store.upsert_member(member, None).unwrap();
    let (acp, relay, _notices) = host_that_notices();
    let agent = AgentId("asking-look-paused-agent".into());
    let prompts = acp.install_scripted_agent(agent, &chat.0, vec![]);
    wants_another_look(&store, id, &chat);
    crate::crew::follow_up::queue_edit(&acp, &relay, &store, &chat.0);
    edit_is_settled(&store, id).await;
    assert_eq!(follow_up(&store, id), "delivered");
    assert_eq!(prompts.lock().len(), 1);

    let id = "asking-look-left";
    let (store, chat) = member_in(id, &["default"]);
    let agent = AgentId("asking-look-left-agent".into());
    let prompts = acp.install_scripted_agent(agent, &chat.0, vec![]);
    wants_another_look(&store, id, &chat);
    store.let_go(id).unwrap();
    crate::crew::follow_up::queue_edit(&acp, &relay, &store, &chat.0);
    edit_is_given_up(&store, id).await;
    assert!(prompts.lock().is_empty());
}

#[test]
fn an_option_that_lets_the_agent_skip_questions_is_said() {
    let mut member = test_member("asking-policy");
    member.brain.mode = Some("default".into());
    assert_eq!(
        asks_of(&member, None, may_ask),
        asks(AskLevel::Some, "default")
    );
    let never = ("approval_policy".to_string(), "never".to_string());
    member.brain.config_options.extend([never]);
    assert_eq!(
        asks_of(&member, None, may_ask),
        asks(AskLevel::Never, "default")
    );
}

/// An option turned off only in the chat comes back with the next chat when
/// the member's record turns it on.
#[test]
fn a_refusal_knows_an_option_the_member_keeps_from_one_of_the_chat() {
    let mut member = crate::crew::test_member("asking-option");
    assert!(!saves_an_option_that_never_asks(&member, "auto_approve"));
    let options = &mut member.brain.config_options;
    options.insert("auto_approve".to_string(), "true".to_string());
    assert!(saves_an_option_that_never_asks(&member, "auto_approve"));
    assert!(!saves_an_option_that_never_asks(&member, "sandbox_mode"));
    let options = &mut member.brain.config_options;
    options.insert("auto_approve".to_string(), "false".to_string());
    assert!(!saves_an_option_that_never_asks(&member, "auto_approve"));
}

/// An OpenCode under a custom id is held to the same check.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_on_a_custom_opencode_entry_is_checked_as_opencode() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-custom-opencode";
    crew.set(id, |member| {
        member.brain.agent_id = "custom-crew-opencode".into();
        member.brain.mode = Some("plan".into());
    });
    let mut config = crew.host.mock_agent_config(&[
        ("MOCK_SESSION_IDS", "unique"),
        ("MOCK_MODES", "build;build,plan,troupe-ask"),
    ]);
    config.config_id = Some("custom-crew-opencode".into());
    config.args.push("@opencode/cli".into());
    config.args.push("acp".into());
    let resolve = move |_: &str| Some(config.clone());
    let chat = open_member_chat(&crew.host.acp, &crew.store, id, &resolve).await;
    let chat = SessionId(chat.expect("the member chat opens"));
    // This scripted agent is no OpenCode 2, so its `troupe-ask` is not Troupe's.
    match crew.turn(&chat).await {
        Err(PromptTurnError::CannotAsk(refusal)) => assert_eq!(refusal.why, CannotAskWhy::NoAskingMode),
        other => panic!("the turn was not refused: {other:?}"),
    }
    assert_eq!(crew.asks(id), asks(AskLevel::Never, "build"));
    crew.stop_agents().await;
}

/// One whole turn on OpenCode 2, whose asking mode Troupe adds. The process has
/// no approvals the user saved, whatever the member is set to, so a group that
/// asks can have the next turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_on_opencode_runs_in_the_asking_mode_when_it_has_to_ask() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-opencode-two";
    crew.set(id, |member| {
        member.brain.agent_id = "opencode".into();
        member.approvals = SubagentApprovals::AllowAll;
    });
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("mock.py");
    std::fs::write(&script, crate::acp::manager::opencode_safety::tests::MOCK).unwrap();
    let at_home = home.path().to_str().unwrap();
    let mut config = crew.host.mock_agent_config(&[
        ("HOME", at_home),
        ("USERPROFILE", at_home),
        ("XDG_CONFIG_HOME", at_home),
    ]);
    config.config_id = Some("acp-registry:opencode".into());
    config.name = "OpenCode".into();
    config.command = find_python().expect("python runs the scripted agents").into();
    config.args = vec!["-u".into(), script.to_string_lossy().into_owned()];
    let resolve = move |_: &str| Some(config.clone());
    let chat = open_member_chat(&crew.host.acp, &crew.store, id, &resolve).await;
    let chat = SessionId(chat.expect("the member chat opens"));
    let agent = crew.agent(&chat).await;
    assert_eq!(crew.host.acp.opencode_kind_that_asks(&agent), Some("opencode"));

    assert_eq!(crew.turn(&chat).await.unwrap(), "build");
    assert_eq!(crew.group_turn(&chat).await.unwrap(), "troupe-ask");
    assert_eq!(crew.turn(&chat).await.unwrap(), "build");
    crew.set(id, |member| member.approvals = SubagentApprovals::Ask);
    for chosen in [None, Some("plan")] {
        crew.set(id, |member| member.brain.mode = chosen.map(str::to_string));
        assert_eq!(crew.turn(&chat).await.unwrap(), "troupe-ask", "{chosen:?}");
        assert_eq!(crew.asks(id), asks(AskLevel::First, "troupe-ask"));
    }
    crew.stop_agents().await;
}
#[cfg(unix)]
#[path = "antigravity_asking_tests.rs"]
mod antigravity;
