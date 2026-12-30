//! What clients read of a long talk: of the one with a member on its chat, and
//! of a group in the list of groups.

use std::sync::atomic::AtomicUsize;

use super::*;
use crate::acp::session_persistence::{PersistedEventRecord, SESSION_SCHEMA_VERSION};
use crate::crew::another_ai::GoOn;
use crate::crew::long_talk::MESSAGES;
use crate::crew::view_value;
use crate::web::sink::AcpEvent;
use crate::web::ws::OutboundReceiver;

impl Host {
    /// The agent of `chat` has `used` of 100 in use.
    fn uses(&self, chat: &str, used: u64) {
        let event = AcpEvent {
            sid: Some(chat.to_string()),
            type_: events::EVENT_USAGE_UPDATE,
            payload: json!({ "sessionId": chat, "used": used, "size": 100 }),
        };
        self.engine.hears_size(chat, &event);
    }

    /// The chats of ana that the view calls long.
    fn long_chats(&self) -> Vec<String> {
        let view = view_value(&self.crew.view());
        let chats = view["members"][0]["chats"].as_array().unwrap().iter();
        let long = chats.filter(|chat| chat["isLong"] == true);
        long.map(|chat| chat["chatId"].as_str().unwrap().to_string())
            .collect()
    }

    fn is_group_long(&self) -> bool {
        let list = watch::groups_value(&self.crew, &self.engine.store);
        list["groups"][0]["isLong"] == true
    }

    /// The message that began the topic of now, as the list of groups says it.
    fn topic_in_list(&self) -> Option<String> {
        let list = watch::groups_value(&self.crew, &self.engine.store);
        list["groups"][0]["topic"].as_str().map(str::to_string)
    }

    /// People post `times` more messages, which nobody answers.
    fn people_post(&self, times: usize) {
        let store = &self.engine.store;
        for _ in 0..times {
            store.post(GROUP, "More", &[], vec![], None, now()).unwrap();
        }
    }

    fn list(&self) -> List {
        let (out, frames) = outbound_channel(64, 15);
        let watches = self.relay.watches();
        watches
            .subscribe(WatchKind::Crew, watch::GROUPS_SCOPE, &out, || Value::Null)
            .unwrap();
        List(frames)
    }
}

/// The list of groups on a device.
struct List(OutboundReceiver);

impl List {
    /// Whether the group is long in the next list that comes.
    async fn next(&mut self) -> bool {
        loop {
            let frame = tokio::time::timeout(ROUND, self.0.recv()).await;
            let Some(Outbound::Watch(frame)) = frame.expect("a list comes") else {
                continue;
            };
            if let Some(delta) = frame.delta_value() {
                return delta["groups"][0]["isLong"] == true;
            }
        }
    }
}

#[tokio::test]
async fn a_long_talk_with_a_member_is_said_once_and_a_new_topic_is_short() {
    let host = host(&["ana"], Some("ana"));
    let views = Arc::new(AtomicUsize::new(0));
    let sent = Arc::clone(&views);
    host.crew.on_change(move |_| {
        sent.fetch_add(1, Ordering::SeqCst);
    });
    let own = chat_of("ana");
    host.uses(&own, 40);
    host.uses(&own, 60);
    host.wait("the talk is long", || host.long_chats() == [own.clone()])
        .await;
    host.uses(&own, 80);
    // The other chats of a member are no talk with it.
    host.uses(&teammates_chat_of("ana"), 80);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(views.load(Ordering::SeqCst), 1);
    assert_eq!(host.long_chats(), std::slice::from_ref(&own));

    let member = host.crew.state().member("ana").cloned().unwrap();
    let topic = GoOn {
        agent: "",
        instead_of: &own,
        may_approve: false,
        new_topic: true,
    };
    host.crew
        .goes_on_in(&member, &topic, "ana-2", true)
        .unwrap();
    assert!(host.long_chats().is_empty());
}

/// Nobody said how much is in use, so what the person wrote is counted when an
/// answer ended. That is all a host that started has as well.
#[tokio::test]
async fn sixty_messages_make_the_talk_with_a_member_long() {
    let host = host_with_history(&["ana"], "ana").await;
    let own = chat_of("ana");
    let history = host.acp.persistence().unwrap();
    for seq in 1..=MESSAGES {
        let record = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: own.clone(),
            seq: u64::try_from(seq).unwrap(),
            type_: "user_prompt".to_string(),
            recorded_at: 1,
            payload: json!({ "content": [{ "type": "text", "text": "Hello" }] }),
        };
        history.enqueue_event(record).unwrap();
    }
    assert!(host.long_chats().is_empty());
    let ends = AcpEvent {
        sid: Some(own.clone()),
        type_: events::EVENT_PROMPT_COMPLETE,
        payload: json!({ "sessionId": own, "stopReason": "end_turn" }),
    };
    host.engine.hears_size(&own, &ends);
    host.wait("the talk is long", || host.long_chats() == [own.clone()])
        .await;
}

#[tokio::test]
async fn a_group_is_long_by_the_member_with_the_most_in_use_until_its_next_topic() {
    let host = host(&["ana", "ben"], Some("ana"));
    let mut held = VecDeque::new();
    for member in ["ana", "ben"] {
        let (turns, mut ends) = holds(1);
        host.agent(member, turns);
        held.append(&mut ends);
    }
    for turn in &host.send("Is it paid?", &["ana", "ben"]) {
        host.runs(turn).await;
    }
    host.uses(&group_chat_of("ana"), 20);
    assert!(!host.is_group_long());
    host.uses(&group_chat_of("ben"), 60);
    assert!(host.is_group_long());
    assert!(host.long_chats().is_empty(), "their own talks are not");

    // Only a member's first answer to the topic takes a new chat, and the talk is
    // short from the message on.
    host.topic("The new flyer", &["ana"]);
    assert!(!host.is_group_long());
}

#[tokio::test]
async fn a_group_is_long_after_sixty_messages_of_people_since_its_newest_topic() {
    let host = host(&["ana"], Some("ana"));
    host.people_post(MESSAGES - 1);
    assert!(!host.is_group_long());
    host.people_post(1);
    assert!(host.is_group_long());
    host.topic("The new flyer", &["ana"]);
    assert!(!host.is_group_long());
    host.people_post(MESSAGES - 1);
    assert!(host.is_group_long(), "with the one that began it");
}

/// A client that put the offer of a new topic away has to know the topic of now
/// without having read back to where it began.
#[tokio::test]
async fn the_list_names_the_message_that_began_the_newest_topic() {
    let host = host(&["ana"], Some("ana"));
    host.people_post(1);
    assert_eq!(host.topic_in_list(), None);
    for text in ["The new flyer", "The beans"] {
        let (message, _) = host.topic(text, &["ana"]);
        host.people_post(1);
        assert_eq!(host.topic_in_list(), Some(message.id));
    }
}

#[tokio::test]
async fn a_group_is_not_long_any_more_once_an_ai_says_how_much_it_has_in_use() {
    let host = host(&["ana"], Some("ana"));
    host.agent("ana", vec![]);
    let turn = host.send("Is it paid?", &[]).remove(0);
    host.ended(&turn.id).await;
    host.people_post(MESSAGES);
    assert!(host.is_group_long());
    let mut list = host.list();
    host.uses(&group_chat_of("ana"), 10);
    while list.next().await {}
    assert!(!host.is_group_long());
}

/// Before the logs were read nobody knows whether the AI says it, so 60 messages
/// say nothing yet. Then the list is sent, whatever it says.
#[tokio::test]
async fn a_host_that_starts_says_of_a_group_only_what_it_knows() {
    for (in_use, is_long) in [(None, true), (Some(10), false), (Some(60), true)] {
        let first = host_with_history(&["ana"], "ana").await;
        first.agent("ana", vec![]);
        let turn = first.send("Is it paid?", &[]).remove(0);
        first.ended(&turn.id).await;
        first.people_post(MESSAGES);
        let history = first.acp.persistence().unwrap();
        if let Some(used) = in_use {
            let chat = group_chat_of("ana");
            history.flush_session(&chat).await.unwrap();
            let last = history.last_seq(&chat).unwrap();
            let record = PersistedEventRecord {
                schema_version: SESSION_SCHEMA_VERSION,
                session_id: chat.clone(),
                seq: last + 1,
                type_: "usage_update".to_string(),
                recorded_at: 1,
                payload: json!({ "sessionId": chat, "used": used, "size": 100 }),
            };
            history.enqueue_event(record).unwrap();
        }

        let (crew, dir) = (Arc::new(CrewStore::open(first.dir.path())), first.dir);
        let host = start_with(dir, crew, Some(history), Box::new(|_| None));
        host.wait("an open queue", || host.engine.is_open()).await;
        let mut list = host.list();
        assert!(!host.is_group_long(), "{in_use:?}: nobody knows yet");
        // The reading is set for later by now.
        tokio::time::sleep(Duration::from_millis(5)).await;
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(21)).await;
        tokio::time::resume();
        let what = "the logs are read";
        host.wait(what, || host.crew.long_talks().were_read()).await;
        while list.next().await != is_long {}
        assert_eq!(host.is_group_long(), is_long, "{in_use:?}");
    }
}
