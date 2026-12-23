#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A member set to "Ask me first" runs every turn in a mode that asks. The
//! real-loop tests run a scripted agent that starts each process in the mode
//! `MOCK_MODES` names, also for a chat it resumes, and answers `mode` with the
//! mode it is in.

use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};

use super::*;
use crate::acp::chat_turn::{live_owner, owner_for_send};
use crate::acp::claude_limit::real_loop_tests::{texts, Host};
use crate::acp::limit_runtime::{relaunch, Relaunch};
use crate::crew::{chat::open_member_chat, installed_for_test, test_member};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnError, PromptTurnRequest, TurnOrigin};

const CLAUDE_LIKE: &str = "bypassPermissions;default,acceptEdits,plan,bypassPermissions";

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

    /// The home chat of member `id`, on a scripted agent that reads `env`.
    async fn open(&self, id: &str, env: &[(&str, &str)]) -> SessionId {
        let mut vars = vec![("MOCK_SESSION_IDS", "unique")];
        vars.extend(env);
        let config = self.host.mock_agent_config(&vars);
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

    /// The mode the next turn of `chat` runs in, as the agent tells it.
    async fn turn(&self, chat: &SessionId) -> Result<String, PromptTurnError> {
        let agent = owner_for_send(&self.host.acp, chat).await.unwrap();
        let blocks = vec![ContentBlock::Text(TextContent::new("mode"))];
        let request = PromptTurnRequest {
            agent_id: agent,
            session_id: chat.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(format!("client-turn-{}", uuid::Uuid::new_v4())),
            origin: TurnOrigin::User,
        };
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

fn asks(level: AskLevel, mode: &str) -> Option<Asks> {
    Some(Asks {
        level,
        mode: mode.to_string(),
        read_only: false,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_runs_in_an_asking_mode_from_its_first_turn_and_after_an_account_move() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let chat = crew.hire("asking-first", CLAUDE_LIKE, |_| {}).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");
    assert_eq!(crew.asks("asking-first"), asks(AskLevel::First, "default"));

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

    // Back on "Just do it" the host answers for the user; the mode of the chat
    // is the user's to change again.
    crew.set(id, allow);
    let agent = crew.agent(&chat).await;
    let set = crew
        .host
        .acp
        .set_mode(&agent, chat.clone(), "bypassPermissions".into());
    set.await.unwrap();
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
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

    for (picked, runs) in [("plan", "plan"), ("bypassPermissions", "acceptEdits")] {
        let agent = crew.agent(&chat).await;
        let set = crew.host.acp.set_mode(&agent, chat.clone(), picked.into());
        set.await.unwrap();
        assert_eq!(crew.turn(&chat).await.unwrap(), runs, "after {picked}");
    }

    // On purpose, also when it never asks.
    crew.set(id, |member| {
        member.brain.mode = Some("bypassPermissions".into())
    });
    let agent = crew.agent(&chat).await;
    let set = crew
        .host
        .acp
        .set_mode(&agent, chat.clone(), "bypassPermissions".into());
    set.await.unwrap();
    assert_eq!(crew.turn(&chat).await.unwrap(), "bypassPermissions");
    assert_eq!(crew.asks(id), asks(AskLevel::Never, "bypassPermissions"));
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
    assert!(message.starts_with("CREW_CANNOT_ASK_FIRST: Member asking-never is set to"));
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
    assert_eq!(crew.asks("asking-partly"), asks(AskLevel::First, "default"));
    let modes = "bypass;bypass,agent,accept-edits";
    let chat = crew.hire("asking-partly", modes, |_| {}).await;
    assert_eq!(crew.turn(&chat).await.unwrap(), "accept-edits");
    assert_eq!(
        crew.asks("asking-partly"),
        asks(AskLevel::Some, "accept-edits")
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
    crew.set("asking-option", |_| {});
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

fn modes(current: &str, offered: &[&str]) -> Modes {
    let list: Vec<Value> = offered.iter().map(|id| json!({ "id": id })).collect();
    let modes = json!({ "currentModeId": current, "availableModes": list });
    Modes::read(Some(&modes), None)
}

/// The modes each agent offers, with the one its new chats start in first.
#[test]
fn each_agent_gets_its_best_asking_mode() {
    let agents: [(&[&str], &str); 5] = [
        (
            &[
                "auto",
                "default",
                "acceptEdits",
                "plan",
                "bypassPermissions",
            ],
            "default",
        ),
        (
            &["agent", "read-only", "workspace-write", "agent-full-access"],
            "read-only",
        ),
        (&["agent", "plan", "ask"], "ask"),
        (&["accept-edits", "smart", "ask", "plan", "bypass"], "ask"),
        (&["default", "accept-edits", "plan"], "default"),
    ];
    for (offered, asking) in agents {
        let picked = modes(offered[0], offered).pick(None);
        assert_eq!(picked, Ok(Some(asking.to_string())), "{offered:?}");
    }
}

#[test]
fn the_view_names_what_an_unset_member_gets_on_each_agent() {
    let view = Asking::default().view(&CrewState::default());
    let agents = serde_json::to_value(&view.agents).unwrap();
    assert_eq!(
        agents,
        json!({
            "antigravity-acp": { "level": "first", "mode": "default" },
            "claude-acp": { "level": "first", "mode": "default" },
            "codex-acp": { "level": "first", "mode": "read-only" },
            "cursor": { "level": "first", "mode": "ask", "readOnly": true },
            "devin": { "level": "first", "mode": "ask", "readOnly": true },
        })
    );
}

#[test]
fn a_chosen_mode_is_set_again_unless_the_chat_is_in_a_stricter_one() {
    let claude = ["default", "acceptEdits", "plan", "bypassPermissions"];
    let pick = |now: &str, chosen: &str| modes(now, &claude).pick(Some(chosen)).unwrap().unwrap();
    assert_eq!(pick("acceptEdits", "acceptEdits"), "acceptEdits");
    assert_eq!(pick("bypassPermissions", "acceptEdits"), "acceptEdits");
    assert_eq!(pick("plan", "acceptEdits"), "plan");
    // A mode the agent no longer offers cannot be kept: the member asks.
    assert_eq!(pick("bypassPermissions", "auto"), "default");
    // A mode the host does not know is the user's choice too.
    let own = modes("code", &["code", "architect"]);
    assert_eq!(
        own.pick(Some("architect")),
        Ok(Some("architect".to_string()))
    );
    assert_eq!(own.pick(None), Ok(Some("code".to_string())));
    assert_eq!(modes("", &[]).pick(None), Ok(None));
}

#[test]
fn an_option_that_lets_the_agent_skip_questions_is_said() {
    let mut member = test_member("asking-policy");
    member.brain.mode = Some("default".into());
    assert_eq!(asks_of(&member, None), asks(AskLevel::First, "default"));
    let never = ("approval_policy".to_string(), "never".to_string());
    member.brain.config_options.extend([never]);
    assert_eq!(asks_of(&member, None), asks(AskLevel::Never, "default"));
}
