//! A new topic in a group: who gets a new chat for it and when, and what becomes
//! of the work from before it.

use super::*;
use crate::acp::claude_limit::real_loop_tests::Host as RealHost;
use crate::acp::manager::ReapRecord;
use crate::acp::AgentActivity;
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
                Entry::Message(posted) => message = Some(*posted),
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

/// What an agent has going on beside its turns.
type Still = fn(&mut AgentActivity);
const A_HELPER: Still = |now| now.running_subagents = 1;
const A_QUESTION: Still = |now| now.pending_questions = 1;
const A_COMMAND: Still = |now| now.running_background_commands = 1;
const BOTH: Still = |now| {
    A_HELPER(now);
    A_COMMAND(now);
};

impl Host {
    /// Ana's agent for her old chat, on which `still` goes on without an end.
    fn never_ends(&self, still: Still) -> Arc<ReapRecord> {
        let chats = HashSet::from([group_chat_of("ana")]);
        let agent = agent_of("ana");
        let acp = &self.acp;
        let record = acp.install_test_agent_with_reap_state(agent, chats, false, false);
        still(&mut record.activity.lock());
        record
    }

    async fn waits_here(&self, turn: &Turn) {
        let here = WaitsFor::Place(Some(Place::Group {
            id: GROUP.to_string(),
        }));
        let waits = |turn: &Turn| turn.waits_for.as_ref() == Some(&here);
        self.until(&turn.id, waits).await;
        self.engine.wake();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(self.turn(&turn.id).state, TurnState::Queued);
    }

    /// `turn` answers in a new chat, and the old one keeps the mark.
    async fn begins_the_topic(&self, turn: &Turn) -> Turn {
        let done = self.ended(&turn.id).await;
        assert_eq!(
            (done.state, done.reason.as_deref()),
            (TurnState::Done, None)
        );
        let new = done.chat_id.clone().unwrap();
        let old = group_chat_of("ana");
        assert_ne!(new, old);
        let chats = [(old, true, true), (new, false, false)];
        assert_eq!(self.group_chats("ana"), chats);
        done
    }

    async fn is_quit(&self, agent: &ReapRecord) {
        self.wait("the old agent quits", || *agent.shut_down.lock())
            .await;
    }

    async fn quit_all(&self) {
        for agent in self.acp.list_agents() {
            let _ = self.acp.kill(&agent).await;
        }
    }
}

/// Ana answered a message in her old chat. A new one gets an agent that answers a
/// message that says "mode".
async fn answered_once(real: &RealHost) -> (Host, Turn) {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), &["ana"]).await;
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let mut config = real.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    config.config_id = Some("another-agent".to_string());
    let resolve: OwnedResolver = Box::new(move |_| Some(config.clone()));
    let host = start_with(dir, crew, Some(history), resolve);
    let old = group_chat_of("ana");
    host.acp
        .install_scripted_agent(agent_of("ana"), &old, vec![]);
    let turn = host.send("Is it paid?", &[]).remove(0);
    let turn = host.ended(&turn.id).await;
    assert_eq!(turn.chat_id, Some(old));
    (host, turn)
}

/// The host takes the turn at each look, and puts it back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_topic_that_waits_is_never_shown_at_work() {
    let Some(real) = RealHost::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let (host, _) = answered_once(&real).await;
    let old = host.never_ends(A_HELPER);
    let (out, mut frames) = outbound_channel(256, 15);
    let watches = host.relay.watches();
    let scope = watch::group_scope(GROUP);
    watches
        .subscribe(WatchKind::Crew, &scope, &out, || Value::Null)
        .unwrap();
    let topic = host.topic("mode", &[]).1.remove(0);
    host.waits_here(&topic).await;
    for _ in 0..20 {
        host.engine.wake();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let mut states = Vec::new();
    while let Ok(Some(frame)) =
        tokio::time::timeout(Duration::from_millis(100), frames.recv()).await
    {
        let Outbound::Watch(frame) = frame else {
            continue;
        };
        let delta = frame.delta_value().cloned().unwrap_or_default();
        let rows = delta["entries"].as_array().into_iter().flatten();
        let rows = rows.filter(|row| row["id"] == json!(topic.id));
        states.extend(rows.map(|row| row["state"].clone()));
    }
    assert!(!states.is_empty());
    assert!(states.iter().all(|state| state == "queued"), "{states:?}");
    old.activity.lock().running_subagents = 0;
    host.engine.wake();
    host.begins_the_topic(&topic).await;
    host.quit_all().await;
}

/// Nothing else ends a helper whose end never comes, or a question that nobody
/// answers. The turn would wait for a day.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_and_try_again_end_what_a_topic_waits_for() {
    let Some(real) = RealHost::start(&[("default", 10.0)], "default").await else {
        return;
    };
    for still in [A_HELPER, A_QUESTION] {
        let (host, _) = answered_once(&real).await;
        let old = host.never_ends(still);
        let topic = host.topic("mode", &[]).1.remove(0);
        host.waits_here(&topic).await;
        assert!(!*old.shut_down.lock());

        assert_eq!(host.engine.stop_turn(&topic.id).unwrap(), 1);
        host.is_quit(&old).await;
        assert_eq!(host.turn(&topic.id).state, TurnState::Stopped);

        // Something goes on there again.
        let old = host.never_ends(still);
        let again = host.engine.retry(&topic.id, None).unwrap();
        host.begins_the_topic(&again).await;
        host.is_quit(&old).await;
        host.quit_all().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_on_what_the_member_did_before_lets_the_topic_begin_at_once() {
    let Some(real) = RealHost::start(&[("default", 10.0)], "default").await else {
        return;
    };
    for still in [A_HELPER, A_QUESTION] {
        let (host, before) = answered_once(&real).await;
        let old = host.never_ends(still);
        let topic = host.topic("mode", &[]).1.remove(0);
        host.waits_here(&topic).await;
        assert_eq!(host.engine.stop_turn(&before.id).unwrap(), 0);
        host.begins_the_topic(&topic).await;
        host.is_quit(&old).await;
        host.quit_all().await;
    }
}

/// The turn before the topic has a Stop of its own.
#[tokio::test]
async fn a_stop_on_the_topic_leaves_the_turn_before_it() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    let runs = host.send("Is it paid?", &[]).remove(0);
    host.runs(&runs).await;
    let topic = host.topic("The new flyer", &[]).1.remove(0);
    assert_eq!(host.engine.stop_turn(&topic.id).unwrap(), 1);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(host.turn(&runs.id).state, TurnState::Running);
    release(&mut ends);
    assert_eq!(host.ended(&runs.id).await.state, TurnState::Done);
}

/// Nobody waits for a command. Nobody hears of it any more either, so the turn
/// that stopped it says so, and only that one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_that_the_topic_stopped_is_told_once() {
    let Some(real) = RealHost::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let (host, _) = answered_once(&real).await;
    let old = host.never_ends(A_COMMAND);
    let topic = host.topic("mode", &[]).1.remove(0);
    let told = host.begins_the_topic(&topic).await;
    host.is_quit(&old).await;
    assert!(says_commands_stopped(&told));

    for later in [
        host.send("mode", &[]).remove(0),
        host.topic("mode", &[]).1.remove(0),
    ] {
        let later = host.ended(&later.id).await;
        assert_eq!(later.state, TurnState::Done);
        assert!(!says_commands_stopped(&later));
    }
    host.quit_all().await;
}

fn says_commands_stopped(turn: &Turn) -> bool {
    let turn = serde_json::to_value(turn).unwrap();
    turn.get("commandsStopped").is_some_and(|said| said == true)
}

/// The press ends the command with the helper, before the topic begins.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_that_ended_with_a_press_is_told_too() {
    let Some(real) = RealHost::start(&[("default", 10.0)], "default").await else {
        return;
    };
    for (still, told) in [(BOTH, true), (A_HELPER, false)] {
        let (host, _) = answered_once(&real).await;
        let old = host.never_ends(still);
        let topic = host.topic("mode", &[]).1.remove(0);
        host.waits_here(&topic).await;
        host.engine.stop_turn(&topic.id).unwrap();
        host.is_quit(&old).await;

        let again = host.engine.retry(&topic.id, None).unwrap();
        let first = host.begins_the_topic(&again).await;
        assert_eq!(says_commands_stopped(&first), told);
        let later = host.send("mode", &[]).remove(0);
        assert!(!says_commands_stopped(&host.ended(&later.id).await));
        host.quit_all().await;
    }
}
