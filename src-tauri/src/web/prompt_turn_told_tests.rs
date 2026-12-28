//! What a member's session is told on each turn, and that a turn that may not
//! have reached it is followed by one that tells it again. See
//! [`crate::crew::told`].

use super::*;
use crate::acp::antigravity_agent::AntigravityLaunchAuth;
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::codex_agent::CodexLaunchAuth;
use crate::acp::events;
use crate::acp::manager::{AgentLaunch, FakeTurn};
use crate::acp::orchestrator::SubagentApprovals;
use crate::crew::memory::MemoryChange;
use crate::crew::CrewGroup;
use agent_client_protocol::schema::v1::{StopReason, ToolCall, ToolKind};
use serde_json::{json, Value};

const ROLE: &str = "You are this Troupe crew member.";
const NOTES: &str = "These are your notes as they are now";

/// Whether the turn tells the whole role and all notes.
fn tells_all(prompt: &[String]) -> bool {
    let all = prompt.concat();
    all.contains(ROLE) && all.contains(NOTES)
}

/// Which of `texts`, sent one after the other, came with everything.
async fn told_in(env: &Env, texts: &[&str]) -> Vec<bool> {
    let before = env.prompts.lock().len();
    for text in texts {
        // A turn that goes wrong is one of the cases.
        let _ = env.user_turn(text).await;
    }
    let received = env.received(before + texts.len()).await;
    received[before..]
        .iter()
        .map(|sent| tells_all(sent))
        .collect()
}

/// [`member_chat`] with an agent whose turns end as `turns` say, then well.
async fn scripted(member: &str, chat: &str, turns: Vec<FakeTurn>) -> Env {
    let mut env = member_chat(member, chat, "Sells shoes.").await;
    env.agent = AgentId(format!("scripted-{member}"));
    env.prompts = env
        .acp
        .install_scripted_agent(env.agent.clone(), chat, turns);
    env
}

fn add_note(member: &str, text: &str) {
    let crew = crate::crew::installed_for_test();
    crew.change_memory(member, MemoryChange::Add(text)).unwrap();
}

/// A group of `member` alone in which nobody asks first.
fn save_group(member: &str, id: &str, brief: &str) {
    let group = json!({ "id": id, "name": id, "members": [member], "brief": brief });
    let mut group: CrewGroup = serde_json::from_value(group).unwrap();
    group.approvals = SubagentApprovals::AllowAll;
    let crew = crate::crew::installed_for_test();
    crew.upsert_group(group).unwrap();
}

impl Env {
    /// Opens the chat `member` has for the group `id`.
    async fn group_chat(&self, member: &str, id: &str) -> (AgentId, SessionId, Prompts) {
        save_group(member, id, "");
        let chat = SessionId(format!("chat-{id}"));
        self.persistence
            .register_session(SessionRegistration {
                session_id: chat.0.clone(),
                cwd: self._dir.path().join("cwd"),
                ..Default::default()
            })
            .await
            .unwrap();
        crate::crew::installed_for_test().chat_in_group(member, id, &chat.0);
        let agent = AgentId(format!("agent-{id}"));
        let sessions = HashSet::from([chat.0.clone()]);
        let prompts = self
            .acp
            .install_test_agent_capturing_prompts(agent.clone(), sessions);
        (agent, chat, prompts)
    }

    fn agent_reports(&self, type_: &'static str, payload: &impl serde::Serialize) {
        events::fan_out(self.acp.sinks(), Some(&self.chat.0), type_, payload);
    }
}

fn last(prompts: &Prompts) -> Vec<String> {
    text_blocks(prompts.lock().last().unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_note_from_one_group_is_all_the_other_chats_are_told() {
    let member = "told-raka";
    let env = member_chat(member, "chat-told-raka", "Sells shoes.").await;
    let own = (env.agent.clone(), env.chat.clone(), env.prompts.clone());
    add_note(member, "The shop opens at nine");
    let chats = [
        env.group_chat(member, "told-shop").await,
        env.group_chat(member, "told-launch").await,
        own,
    ];
    for (agent, chat, prompts) in &chats {
        env.user_turn_in(agent, chat, "Hello").await.unwrap();
        assert!(tells_all(&last(prompts)));
        env.user_turn_in(agent, chat, "And now?").await.unwrap();
        assert_eq!(last(prompts), ["And now?"]);
    }

    // As the member does it, in its first chat.
    let crew = crate::crew::installed_for_test();
    let id = MemberId::parse(member).unwrap();
    let file = crew.homes().home_dir(&id).join("MEMORY.md");
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str("- The price is five <!-- crew-note:price added:2 -->\n");
    std::fs::write(&file, text).unwrap();
    for (agent, chat, prompts) in &chats[1..] {
        env.user_turn_in(agent, chat, "Go on").await.unwrap();
        let told = last(prompts);
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(
            told[1].starts_with("<troupe-memory>")
                && told[1].contains("Added:\n- The price is five <!-- crew-note:price"),
            "{told:?}"
        );
        for known in [ROLE, "opens at nine", "<troupe-place"] {
            assert!(!told[1].contains(known), "{told:?}");
        }
        env.user_turn_in(agent, chat, "Thanks").await.unwrap();
        assert_eq!(last(prompts), ["Thanks"]);
    }
    let shown = env.recorded_prompts().await;
    assert_eq!(shown, [["Hello"], ["And now?"], ["Go on"], ["Thanks"]]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removed_note_is_named_in_the_next_turn() {
    let env = member_chat("told-gone", "chat-told-gone", "Sells shoes.").await;
    for note in ["Opens at nine", "Closes at five", "Closed on Sunday"] {
        add_note("told-gone", note);
    }
    env.user_turn("Hello").await.unwrap();
    let crew = crate::crew::installed_for_test();
    let gone = crew.member_memory("told-gone").unwrap().notes.remove(1).id;
    crew.change_memory("told-gone", MemoryChange::Remove(&gone))
        .unwrap();
    env.user_turn("And now?").await.unwrap();

    let told = last(&env.prompts).pop().unwrap();
    assert!(
        told.contains("Removed, so these no longer count:"),
        "{told}"
    );
    assert!(told.contains(&format!("crew-note:{gone}")), "{told}");
    assert!(!told.contains("Opens at nine"), "{told}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_chat_is_told_once_what_the_group_is() {
    let member = "told-place";
    let env = member_chat(member, "chat-told-place", "Sells shoes.").await;
    let (agent, chat, prompts) = env.group_chat(member, "told-place-shop").await;
    for (text, is_told) in [("Hello", true), ("And now?", false)] {
        env.user_turn_in(&agent, &chat, text).await.unwrap();
        let told = last(&prompts).concat();
        assert_eq!(told.contains("`groups/told-place-shop/`"), is_told);
    }
    save_group(member, "told-place-shop", "We ship on Friday.");
    env.user_turn_in(&agent, &chat, "Go on").await.unwrap();
    let told = last(&prompts);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[1].starts_with("<troupe-place"), "{told:?}");
    assert!(told[1].contains("We ship on Friday."), "{told:?}");

    env.user_turn("Hello").await.unwrap();
    assert!(!last(&env.prompts).concat().contains("<troupe-place"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_did_not_end_by_itself_is_followed_by_one_that_tells_again() {
    let turns = vec![
        FakeTurn::Fail("no".to_string()),
        FakeTurn::Timeout,
        FakeTurn::Stop(StopReason::Cancelled),
        FakeTurn::Stop(StopReason::Refusal),
        FakeTurn::Stop(StopReason::EndTurn),
        FakeTurn::Stop(StopReason::Cancelled),
    ];
    let env = scripted("told-cut", "chat-told-cut", turns).await;
    assert_eq!(
        told_in(&env, &["1", "2", "3", "4", "5", "6", "7", "8"]).await,
        [true, true, true, true, true, false, true, false]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_turn_after_a_compaction_tells_everything() {
    let env = scripted("told-compact", "chat-told-compact", Vec::new()).await;
    assert_eq!(told_in(&env, &["1", "2"]).await, [true, false]);

    let (agent_id, session_id) = (env.agent.clone(), env.chat.clone());
    let call = |title: &str, kind| events::ToolCallEvent {
        agent_id: agent_id.clone(),
        session_id: session_id.clone(),
        tool_call: ToolCall::new("call-1", title).kind(kind),
    };
    let compacts = call("Compact conversation", ToolKind::Think);
    env.agent_reports(events::EVENT_TOOL_CALL, &compacts);
    assert_eq!(told_in(&env, &["3", "4"]).await, [true, false], "a call");
    let reads = call("Compact conversation", ToolKind::Read);
    env.agent_reports(events::EVENT_TOOL_CALL, &reads);
    assert_eq!(told_in(&env, &["5"]).await, [false], "another call");

    let marker = events::SessionInfoUpdateEvent {
        agent_id: agent_id.clone(),
        session_id: session_id.clone(),
        title: None,
        compaction: Some(events::OpenCodeCompactionNotice {
            status: "completed".to_string(),
            message_id: None,
            reason: None,
            error_message: None,
        }),
        retry: None,
    };
    env.agent_reports(events::EVENT_SESSION_INFO_UPDATE, &marker);
    assert_eq!(told_in(&env, &["6", "7"]).await, [true, false], "a marker");

    for used in [90_000, 20_000] {
        let usage: Value = json!({ "used": used, "size": 200_000 });
        env.agent_reports(events::EVENT_USAGE_UPDATE, &usage);
    }
    assert_eq!(told_in(&env, &["8", "9"]).await, [true, false], "less used");

    let commands = told_in(&env, &["/compact", "10", "11"]).await;
    assert_eq!(commands, [false, true, false], "a command");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_process_of_the_same_agent_knows_and_another_account_does_not() {
    let chat = "chat-told-moved";
    let mut env = scripted("told-moved", chat, Vec::new()).await;
    let launch = |account: &str| AgentLaunch {
        config: serde_json::from_value(json!({
            "configId": "told-agent", "name": "agent", "command": "node"
        }))
        .unwrap(),
        project_id: None,
        claude: ClaudeLaunchAuth::Account(account.to_string()),
        codex: CodexLaunchAuth::Unmanaged,
        antigravity: AntigravityLaunchAuth::Unmanaged,
    };
    for (process, account, expected) in [
        ("moved-1", "work", [true, false]),
        ("moved-2", "work", [false, false]),
        ("moved-3", "home", [true, false]),
    ] {
        env.agent = AgentId(process.to_string());
        env.prompts = env
            .acp
            .install_scripted_agent(env.agent.clone(), chat, Vec::new());
        env.acp
            .record_launch_for_test(&env.agent, chat, launch(account));
        assert_eq!(told_in(&env, &["1", "2"]).await, expected, "{process}");
    }
}

/// Before, each of these turns carried the whole role and all notes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ten_turns_send_a_long_role_and_long_notes_once() {
    let (role, member) = ("Sells shoes. ".repeat(1600), "told-long");
    assert!(role.len() > 20 * 1024);
    let env = member_chat(member, "chat-told-long", &role).await;
    let crew = crate::crew::installed_for_test();
    let id = MemberId::parse(member).unwrap();
    let note = |n| {
        let fact = "x".repeat(400);
        format!("- {fact} <!-- crew-note:n{n} added:1 -->\n")
    };
    let notes: String = (0..95).map(note).collect();
    assert!(notes.len() > 40 * 1024);
    std::fs::write(crew.homes().home_dir(&id).join("MEMORY.md"), &notes).unwrap();

    for turn in 1..=10 {
        env.user_turn(&format!("Message {turn}")).await.unwrap();
    }
    let bytes = |prompt: &Vec<String>| prompt.iter().map(String::len).sum::<usize>();
    let sent: Vec<usize> = env.received(10).await.iter().map(bytes).collect();
    assert!(sent[0] > role.len() + notes.len(), "{sent:?}");
    let after: usize = sent[1..].iter().sum();
    assert_eq!(after, "Message 2".len() * 8 + "Message 10".len());
    let before = 10 * (role.len() + notes.len());
    assert!(sent.iter().sum::<usize>() * 9 < before, "{sent:?}");
}
