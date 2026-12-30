//! A new topic in a group: who gets a new chat for it and when, and what becomes
//! of the work from before it.

use super::*;
use crate::acp::claude_limit::real_loop_tests::Host as RealHost;
use crate::crew::rooms::model::{Message, Waiting, WaitsFor, Wrote};

#[path = "long_talk_tests.rs"]
mod long_talk_tests;

impl Host {
    /// Posts `text` as a new topic and answers the message and its turns.
    fn topic(&self, text: &str, mentions: &[&str]) -> (Message, Vec<Turn>) {
        let mentions: Vec<String> = mentions.iter().map(|id| (*id).to_string()).collect();
        let entries = self.engine.send_message(Wrote {
            group: GROUP,
            text,
            mentions: &mentions,
            new_topic: true,
            ..Wrote::default()
        });
        let (mut message, mut turns) = (None, Vec::new());
        for entry in entries.unwrap() {
            match entry {
                Entry::Message(posted) => message = Some(posted),
                Entry::Turn(turn) => turns.push(*turn),
            }
        }
        (message.unwrap(), turns)
    }

    /// The chats of `member` for the group: whether each ended, and whether a new
    /// topic began after it.
    fn group_chats(&self, member: &str) -> Vec<(String, bool, bool)> {
        let crew = self.crew.state();
        let chats = crew.chats_of(crew.member(member).unwrap()).into_iter();
        chats
            .filter(|chat| chat.place.group() == Some(GROUP))
            .map(|chat| (chat.chat_id, chat.ended, chat.new_topic))
            .collect()
    }
}

/// The words of the row are those of today: she works in this group.
#[tokio::test]
async fn old_work_ends_in_the_old_chat_before_the_topic_takes_a_new_one() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    let ana = host.agent("ana", turns);
    let runs = host.send("Is it paid?", &[]).remove(0);
    let waits = host.send("And shipped?", &[]).remove(0);
    host.runs(&runs).await;
    let (message, topic) = host.topic("The new flyer", &[]);
    assert!(message.new_topic);

    release(&mut ends);
    host.runs(&waits).await;
    let waits_too = |turn: &Turn| turn.waiting == Some(Waiting::Busy);
    let row = host.until(&topic[0].id, waits_too).await;
    assert_eq!(row.state, TurnState::Queued);
    let old = group_chat_of("ana");
    assert_eq!(host.group_chats("ana"), [(old.clone(), false, false)]);
    release(&mut ends);
    for turn in [&runs, &waits] {
        let turn = host.ended(&turn.id).await;
        assert_eq!(
            (turn.state, turn.chat_id.as_ref()),
            (TurnState::Done, Some(&old))
        );
    }
    // No AI is installed here. The old chat stays until there is a new one.
    let failed = host.ended(&topic[0].id).await;
    assert_eq!(failed.reason.as_deref(), Some("agent_not_installed"));
    assert_eq!(host.group_chats("ana"), [(old, false, false)]);
    assert_eq!(times(&ana, "The new flyer"), 0);
}

#[tokio::test(start_paused = true)]
async fn the_topic_waits_for_what_still_works_in_the_old_chat() {
    let host = host(&["ana"], Some("ana"));
    host.agent("ana", vec![]);
    let turn = host.send("Go", &[]).remove(0);
    host.ended(&turn.id).await;
    let chat = group_chat_of("ana");
    let works = |working| {
        events::emit_agent_working(host.acp.sinks(), &agent_of("ana"), &chat, working);
    };
    works(true);
    let topic = host.topic("The new flyer", &[]).1.remove(0);
    let waits = host.until(&topic.id, |turn| turn.waits_for.is_some()).await;
    let here = Place::Group {
        id: GROUP.to_string(),
    };
    assert_eq!(waits.waits_for, Some(WaitsFor::Place(Some(here))));
    assert_eq!(waits.state, TurnState::Queued);
    works(false);
    host.engine.wake();
    host.ended(&topic.id).await;
}

#[tokio::test]
async fn a_member_that_was_let_go_begins_no_topic() {
    let host = host(&["ana"], Some("ana"));
    let (turns, _ends) = holds(1);
    let ana = host.agent("ana", turns);
    let old = host.send("Is it paid?", &[]).remove(0);
    host.runs(&old).await;
    let topic = host.topic("The new flyer", &[]).1.remove(0);
    host.crew.let_go("ana").unwrap();
    let ended = host.ended(&topic.id).await;
    assert_eq!(ended.reason.as_deref(), Some("member_gone"));
    assert!(!host.crew.ended_for_topic(&group_chat_of("ana")));
    assert_eq!(times(&ana, "The new flyer"), 0);
}

/// The group keeps to itself, and its words stay in it.
#[tokio::test]
async fn the_first_turn_of_a_topic_is_told_little_of_the_old_one() {
    let host = host(&["ana", "ben"], Some("ana"));
    let mut only_here = group(&["ana", "ben"], Some("ana"));
    only_here.keeps_to_itself = true;
    host.crew.upsert_group(only_here).unwrap();
    host.agent("ana", vec![]);
    host.agent("ben", vec![]);
    let old = host.send("The price is 4 EUR", &["ben"]).remove(0);
    let old = host.ended(&old.id).await;
    let topic = host.topic("The new flyer", &["ben"]).1.remove(0);
    let text = |turn: &Turn, chat: &str| host.engine.texts(turn, chat).unwrap().0;

    let heard = text(&topic, "a-new-chat");
    assert!(heard.starts_with("<troupe-new-topic>\n"), "{heard}");
    assert!(
        heard.contains("The user wrote: \"The price is 4 EUR\""),
        "{heard}"
    );
    assert_eq!(heard.matches("4 EUR").count(), 1, "{heard}");
    // What is left of the old topic is told what it was asked.
    let late = NewTurn {
        cause: Cause::Replies,
        from_turn_id: Some(old.id.clone()),
        ..NewTurn::on_message(
            GROUP,
            &old.request_id,
            target(&host.crew.state(), "ben").unwrap(),
        )
    };
    let late = host.engine.store.queue(&late, now()).unwrap();
    let heard = text(&late, "a-new-chat");
    assert!(!heard.contains("troupe-new-topic"), "{heard}");
    assert!(
        heard.contains("nothing yet of the work you go on with"),
        "{heard}"
    );
    assert!(heard.contains("The price is 4 EUR"), "{heard}");
    host.engine.stop_turn(&late.id).unwrap();
}

/// Ana is paused. A person's message still gets its answer, and what a teammate
/// left her waits and then goes on in the chat she has by then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_topic_gets_one_chat_and_late_work_takes_none() {
    let Some(real) = RealHost::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), &["ana"]).await;
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let mut config = real.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    config.config_id = Some("another-agent".to_string());
    let resolve: OwnedResolver = Box::new(move |_| Some(config.clone()));
    let host = start_with(dir, crew, Some(history), resolve);
    let answered = |turn: Turn| {
        let host = &host;
        async move {
            let turn = host.ended(&turn.id).await;
            assert_eq!(
                (turn.state, turn.reason.as_deref()),
                (TurnState::Done, None)
            );
            turn.chat_id.unwrap()
        }
    };

    // The agent of these tests answers a message that says "mode".
    let first = host.send("mode", &[]).remove(0);
    let old = answered(first.clone()).await;
    host.set_paused("ana", true);
    let late = NewTurn {
        cause: Cause::Handoff,
        ask: Some("mode".to_string()),
        ..NewTurn::on_message(
            GROUP,
            &first.request_id,
            target(&host.crew.state(), "ana").unwrap(),
        )
    };
    let late = host.engine.store.queue(&late, now()).unwrap();
    let new = answered(host.topic("mode", &[]).1.remove(0)).await;
    assert_ne!(new, old);
    assert_eq!(host.turn(&late.id).waiting, Some(Waiting::Paused));
    let chats = [(old.clone(), true, true), (new.clone(), false, false)];
    assert_eq!(host.group_chats("ana"), chats);

    host.set_paused("ana", false);
    assert_eq!(answered(late).await, new);
    assert_eq!(answered(host.send("mode", &[]).remove(0)).await, new);
    assert_eq!(host.group_chats("ana"), chats);

    let third = answered(host.topic("mode", &[]).1.remove(0)).await;
    assert!(third != new && third != old);
    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
}
