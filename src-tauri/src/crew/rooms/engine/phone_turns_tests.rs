//! What is different in a turn that was written on the phone: the member asks
//! first, reads where the user is, and only what the user typed there proves
//! anything.

use troupe_protocol::ws::CrewWorkState;

use super::*;
use crate::crew::messenger::test_host::{until, TestHost};
use crate::crew::messenger::test_server::{StandIn, DINA};
use crate::crew::rooms::works::Wish;

#[path = "unseen_tests.rs"]
mod unseen_tests;

/// A member on "Just do it", and Dina with her phone.
struct OnPhone {
    room: Room,
    dina: TestHost,
    telegram: StandIn,
}

impl OnPhone {
    /// The other tests have members in the same crew, so this one has a `name`
    /// that only it uses.
    async fn open(member: &'static str, name: &str, turns: usize) -> Self {
        let room = Room::open(member, turns).await;
        let mut named = room.host.crew.state().member(member).cloned().unwrap();
        named.name = name.to_string();
        room.host.crew.upsert_member(named, None).unwrap();
        let telegram = StandIn::start().await;
        let dina = TestHost::with_dina(&telegram).await;
        // What the members of the other tests ask is not for her.
        dina.store().set_tells(false).unwrap();
        Self {
            room,
            dina,
            telegram,
        }
    }

    /// Dina sends `fields`. Answers the mode of the member's turn for it, and
    /// leaves the turn running.
    async fn begins(&self, fields: Value) -> Option<String> {
        let sent = self.room.prompts.lock().len();
        self.telegram.writes_with(DINA, fields);
        until(|| self.room.prompts.lock().len() > sent).await;
        self.room.host.mode_in(&self.room.own_chat()).await
    }

    async fn ends(&mut self) {
        release(&mut self.room.ends);
        let (sink, chat) = (&self.room.host.engine.sink, self.room.own_chat());
        self.room
            .host
            .wait("the end", || !sink.is_busy(&chat))
            .await;
    }

    /// Dina looks at what was written there, on a screen of Troupe.
    fn looks(&self) {
        let engine = &self.room.host.engine;
        for unseen in engine.store().unseen(|_, _| true).unwrap() {
            assert!(engine.talk_seen(&unseen).unwrap());
        }
    }

    /// The newest prompt.
    fn prompt(&self) -> String {
        let prompts = self.room.prompts.lock();
        let blocks = prompts.last().unwrap().iter();
        let texts = blocks.filter_map(|block| match block {
            ContentBlock::Text(block) => Some(block.text.as_str()),
            _ => None,
        });
        texts.collect()
    }

    fn proves(&self, quote: &str) -> bool {
        let said = self.room.host.crew.said_in(&self.room.own_chat());
        said.expect("the member answers").proves(quote)
    }

    /// The member says that the user wants it to go on until all is done, in
    /// these words.
    fn job(&self, said: &str) -> CrewWorkState {
        let call = UntilDone {
            goal: "Ask all suppliers".to_string(),
            total: None,
            parts: vec![UntilDonePart {
                text: "Ask Bu Sari".to_string(),
                done: false,
                proof: None,
            }],
            next: Wish::GoOn,
            why: None,
            look_again_in: None,
            user_said: Some(said.to_string()),
        };
        let chat = self.room.own_chat();
        let answered = self.room.host.engine.until_done(&chat, call);
        answered.unwrap().work.state
    }
}

#[tokio::test]
async fn a_member_that_just_does_it_asks_first_there_and_in_troupe_until_that_was_seen() {
    let mut phone = OnPhone::open("phone-ana", "Sarinah", 3).await;
    let mode = phone.begins(json!({ "text": "Sarinah, order it" })).await;
    assert_eq!(mode.as_deref(), ASKING);
    let read = phone.prompt();
    assert!(read.contains("Sarinah, order it"), "{read}");
    let whole = "The user wrote this on their phone and reads your answer there.";
    assert!(read.contains(whole), "{read}");
    phone.ends().await;

    phone.looks();
    let typed = phone.room.mode_of("own-1", TurnOrigin::User).await;
    assert_eq!(typed.as_deref(), OWN);
    assert!(!phone.prompt().contains("troupe-from-phone"));

    let mode = phone.begins(json!({ "text": "Sarinah, and now?" })).await;
    assert_eq!(mode.as_deref(), ASKING);
    let read = phone.prompt();
    assert!(
        read.contains("<troupe-from-phone app=\"Telegram\""),
        "{read}"
    );
    assert!(!read.contains(whole), "the session was told before: {read}");
    phone.ends().await;

    let history = phone.room.host.acp.persistence().unwrap();
    let chat = phone.room.own_chat();
    let kept = history.session_payload_async(&chat).await.unwrap();
    let from = kept
        .messages
        .iter()
        .filter_map(|message| message.via.as_deref());
    assert_eq!(from.collect::<Vec<_>>(), ["telegram", "telegram"]);
}

#[tokio::test]
async fn what_somebody_else_wrote_starts_no_job_and_what_dina_typed_does() {
    const WISH: &str = "keep going until all have answered";
    let mut phone = OnPhone::open("phone-ben", "Wulandari", 3).await;
    phone.room.host.engine.works_are_shown();
    phone.begins(json!({ "text": "Wulandari, a moment" })).await;
    phone.ends().await;
    // It names nobody, and is for the one she wrote to last.
    let forwarded = json!({
        "text": WISH, "forward_origin": { "type": "hidden_user", "sender_user_name": "Rudi" }
    });
    phone.begins(forwarded).await;
    let quoted = format!("> Forwarded from Rudi:\n> {WISH}");
    assert!(phone.prompt().contains(&quoted), "{}", phone.prompt());
    assert!(!phone.proves(WISH));
    assert_eq!(phone.job(WISH), CrewWorkState::Offered);
    phone.ends().await;

    phone
        .begins(json!({ "text": format!("Wulandari, {WISH}") }))
        .await;
    assert!(phone.proves(WISH));
    assert_eq!(phone.job(WISH), CrewWorkState::Working);
}

#[tokio::test]
async fn a_member_whose_ai_cannot_ask_takes_no_work_from_there() {
    let phone = OnPhone::open("phone-cleo", "Kartika", 1).await;
    let (host, member) = (&phone.room.host, phone.room.member);
    host.starts_in(member, "bypassPermissions", &["bypassPermissions"]);
    phone.telegram.writes("Kartika, order it");
    let cannot = ["Kartika can't ask first with this AI. Write to Kartika in Troupe."];
    assert_eq!(phone.dina.hears().await, cannot);
    assert!(phone.room.prompts.lock().is_empty());
}
