//! A note a member writes in a turn is told with that turn, whoever reads the
//! agent's tools. See [`crate::crew::remembered`].

use super::*;
use crate::acp::manager::FakeTurn;
use crate::crew::CrewGroup;
use agent_client_protocol::schema::v1::StopReason;
use serde_json::json;
use tokio::sync::oneshot;
use troupe_protocol::ws::{CrewNoteBy, CrewRemembered};

/// The end of one held turn, and the word that it began.
fn held() -> (FakeTurn, oneshot::Sender<()>, oneshot::Receiver<()>) {
    let (release, released) = oneshot::channel();
    let (entered, begun) = oneshot::channel();
    let turn = FakeTurn::Hold {
        release: released,
        entered,
    };
    (turn, release, begun)
}

/// [`member_chat`] with an agent whose turns go as `turns` say.
async fn scripted(member: &str, chat: &str, turns: Vec<FakeTurn>) -> Env {
    let mut env = member_chat(member, chat, "Sells shoes.").await;
    env.agent = AgentId(format!("scripted-{member}"));
    env.prompts = env
        .acp
        .install_scripted_agent(env.agent.clone(), chat, turns);
    env
}

/// The chat `chat` of the member of `env` in a group of its own, with an agent
/// whose turns go as `turns` say.
async fn in_a_group(
    env: &Env,
    member: &str,
    chat: &str,
    turns: Vec<FakeTurn>,
) -> (AgentId, SessionId) {
    let crew = crate::crew::installed_for_test();
    let group = format!("group-{member}");
    let record = json!({ "id": group, "name": "Shop", "members": [member] });
    let record: CrewGroup = serde_json::from_value(record).unwrap();
    crew.upsert_group(record).unwrap();
    crew.chat_in_group(member, &group, chat);
    let registration = SessionRegistration {
        session_id: chat.to_string(),
        cwd: env._dir.path().join("cwd"),
        ..Default::default()
    };
    env.persistence
        .register_session(registration)
        .await
        .unwrap();
    let agent = AgentId(format!("scripted-{chat}"));
    env.acp.install_scripted_agent(agent.clone(), chat, turns);
    (agent, SessionId(chat.to_string()))
}

fn writes(member: &str, note: &str) {
    let crew = crate::crew::installed_for_test();
    let home = crew.homes().home_dir(&MemberId::parse(member).unwrap());
    let file = home.join("MEMORY.md");
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    std::fs::write(file, format!("{text}{note}\n")).unwrap();
}

fn remembered(member: &str) -> Vec<CrewRemembered> {
    let crew = crate::crew::installed_for_test();
    let changes = crew.remembered.value()["changes"].clone();
    let changes: Vec<CrewRemembered> = serde_json::from_value(changes).unwrap();
    let of_member = |change: &CrewRemembered| change.member_id == member;
    changes.into_iter().filter(of_member).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_note_is_told_with_the_turn_that_wrote_it() {
    let (turn, release, begun) = held();
    let cut = FakeTurn::Stop(StopReason::Cancelled);
    let env = scripted("rem-one", "chat-rem-one", vec![cut, turn]).await;
    let _ = env.user_turn("Hello").await;
    assert!(remembered("rem-one").is_empty());

    let member = async {
        begun.await.unwrap();
        writes("rem-one", "- Closed on Sunday");
        release.send(()).unwrap();
    };
    let (ended, ()) = tokio::join!(env.user_turn("And now?"), member);
    ended.unwrap();
    // The turn is over, so its note is there.
    let found = remembered("rem-one");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text.as_deref(), Some("Closed on Sunday"));
    assert_eq!(found[0].from.chat_id.as_deref(), Some("chat-rem-one"));
    assert!(found[0].from.turn_id.is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_chats_of_one_member_at_once_leave_only_the_date() {
    let member = "rem-two";
    let (own_turn, own_release, own_begun) = held();
    let env = scripted(member, "chat-rem-two", vec![own_turn]).await;
    let (shop_turn, shop_release, shop_begun) = held();
    let (agent, chat) = in_a_group(&env, member, "chat-rem-shop", vec![shop_turn]).await;

    let both = async {
        own_begun.await.unwrap();
        shop_begun.await.unwrap();
        writes(member, "- Whose is this");
        own_release.send(()).unwrap();
        shop_release.send(()).unwrap();
    };
    let own = env.user_turn("Hello");
    let shop = env.user_turn_in(&agent, &chat, "Hello");
    let (own, shop, ()) = tokio::join!(own, shop, both);
    own.unwrap();
    shop.unwrap();
    let found = remembered(member);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].from.by, CrewNoteBy::Unclear);
    assert_eq!(found[0].from.chat_id, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_the_agent_never_got_leaves_the_notes_of_the_other_chat_to_it() {
    let member = "rem-refused";
    let (own_turn, release, begun) = held();
    let env = scripted(member, "chat-rem-refused", vec![own_turn]).await;
    let refused = vec![FakeTurn::Refuse];
    let (agent, chat) = in_a_group(&env, member, "chat-rem-refused-shop", refused).await;

    let meanwhile = async {
        begun.await.unwrap();
        let shop = env.user_turn_in(&agent, &chat, "Hello").await;
        assert!(shop.is_err());
        writes(member, "- Closed on Sunday");
        release.send(()).unwrap();
    };
    let (own, ()) = tokio::join!(env.user_turn("Hello"), meanwhile);
    own.unwrap();
    let found = remembered(member);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].from.by, CrewNoteBy::Member);
    assert_eq!(found[0].from.chat_id.as_deref(), Some("chat-rem-refused"));
}
