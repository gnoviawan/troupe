//! What clients read of a long talk: of the one with a member on its chat, and
//! of a group in the list of groups.

use std::sync::atomic::AtomicUsize;

use super::*;
use crate::acp::session_persistence::{PersistedEventRecord, SESSION_SCHEMA_VERSION};
use crate::crew::another_ai::GoOn;
use crate::crew::long_talk::MESSAGES;
use crate::crew::view_value;
use crate::web::sink::AcpEvent;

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
    assert_eq!(host.long_chats(), [own.clone()]);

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
    let store = &host.engine.store;
    let wrote = |times: usize| {
        for _ in 0..times {
            store.post(GROUP, "More", &[], vec![], None, now()).unwrap();
        }
    };
    wrote(MESSAGES - 1);
    assert!(!host.is_group_long());
    wrote(1);
    assert!(host.is_group_long());
    host.topic("The new flyer", &["ana"]);
    assert!(!host.is_group_long());
    wrote(MESSAGES - 1);
    assert!(host.is_group_long(), "with the one that began it");
}
