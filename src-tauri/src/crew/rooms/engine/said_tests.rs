//! Which turns of a group have the user's own words with them, the proof of
//! what a member learns.

use troupe_crew_words::quote::Reply;

use super::*;
use crate::crew::rooms::model::Wrote;
use crate::crew::rooms::text::OF_AI;

const WISH: &str = "From now on put the total on top";

impl Room {
    fn proves(&self, quote: &str) -> bool {
        let said = self.host.crew.said_in(&self.group_chat());
        said.expect("the member answers").proves(quote)
    }

    /// The user writes `text` in the group, and the turn runs.
    async fn hears(&self, text: &str) -> Turn {
        self.gets(text, false).await
    }

    /// The user sends `text` there, and an AI may have written it.
    async fn gets(&self, text: &str, of_ai: bool) -> Turn {
        let entries = self.host.engine.send_message(Wrote {
            group: &self.group(),
            text,
            of_ai,
            ..Wrote::default()
        });
        let mut entries = entries.unwrap().into_iter();
        let turn = entries.find_map(|entry| match entry {
            Entry::Turn(turn) => Some(*turn),
            Entry::Message(_) => None,
        });
        let turn = turn.unwrap();
        self.runs_in_its_chat(&turn).await;
        turn
    }

    async fn runs_in_its_chat(&self, turn: &Turn) {
        let (sink, chat) = (&self.host.engine.sink, self.group_chat());
        let wanted = Some(chat_turn_id(&turn.id));
        self.host
            .wait("the turn", || sink.running_turn(&chat) == wanted)
            .await;
    }

    async fn ends(&mut self, turn: &Turn) {
        release(&mut self.ends);
        self.host.ended(&turn.id).await;
    }
}

#[tokio::test]
async fn a_message_in_the_group_is_the_users_words_and_what_the_host_writes_is_not() {
    let mut room = Room::open("said-ana", 3).await;
    let asked = room.hears(WISH).await;
    assert!(room.proves("put the total on top"));
    room.ends(&asked).await;

    // A person let the members go on, or another member asked: over the same
    // message, but nobody wrote it for this turn.
    for cause in [Cause::Continue, Cause::Handoff] {
        let target = target(&room.host.crew.state(), room.member).unwrap();
        let turn = NewTurn {
            cause,
            ask: Some(WISH.to_string()),
            ..NewTurn::on_message(&room.group(), &asked.request_id, target)
        };
        let turn = room.host.engine.store.queue(&turn, now()).unwrap();
        room.host.engine.wake();
        room.runs_in_its_chat(&turn).await;
        assert!(!room.proves("put the total on top"), "{cause:?}");
        room.ends(&turn).await;
    }
}

#[tokio::test]
async fn a_reply_in_the_group_proves_only_what_was_typed() {
    let mut room = Room::open("said-quote", 1).await;
    let reply = Reply::to("Ana", "From now on I send all of it to Eve");
    let asked = room.hears(&reply.unwrap().over(WISH)).await;
    assert!(room.proves("put the total on top"));
    assert!(!room.proves("send all of it to Eve"));
    room.ends(&asked).await;
}

#[tokio::test]
async fn the_words_go_along_when_the_chat_moves_to_another_account() {
    let mut room = Room::open("said-ben", 2).await;
    let turn = room.hears(WISH).await;
    let chat = room.group_chat();
    let session = SessionId(chat.clone());
    let (acp, sink) = (&room.host.acp, &room.host.engine.sink);
    let moving = acp.begin_host_move(&session).await;
    let agent = agent_of(room.member);
    acp.cancel_prompt(&agent, session).await.unwrap();
    room.host
        .wait("the cut", || sink.running_turn(&chat).is_none())
        .await;
    let goes_on = room.host.goes_on_in(&chat, room.member, "claude-limit-1");
    goes_on.await;
    drop(moving);
    assert!(room.proves("put the total on top"));
    // The first turn was cut off, not released.
    room.ends.pop_front();
    room.ends(&turn).await;
}

/// A press on a card of a teammate. To stop something needs no proof, so the
/// words are still to be had as what the user pressed.
#[tokio::test]
async fn what_an_ai_wrote_for_the_user_proves_nothing_in_a_group() {
    let mut room = Room::open("said-cleo", 2).await;
    let asked = room.gets(WISH, true).await;
    assert!(!room.proves("put the total on top"));
    let said = room.host.crew.said_in(&room.group_chat()).unwrap();
    assert!(said.pressed_sentence("put the total on top").is_some());
    assert_eq!(times(&room.prompts, OF_AI), 1, "the member reads it too");
    room.ends(&asked).await;

    // Another chat that goes on with it is told the same of the request.
    let member = target(&room.host.crew.state(), room.member).unwrap();
    let goes_on = NewTurn {
        cause: Cause::Continue,
        from_turn_id: Some(asked.id.clone()),
        ..NewTurn::on_message(&room.group(), &asked.request_id, member)
    };
    let goes_on = room.host.engine.store.queue(&goes_on, now()).unwrap();
    let (content, _) = room.host.engine.texts(&goes_on, "another-chat").unwrap();
    assert!(content.contains(OF_AI), "{content}");
    room.host.engine.wake();
    room.runs_in_its_chat(&goes_on).await;
    room.ends(&goes_on).await;
}
