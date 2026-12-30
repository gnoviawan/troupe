//! A new topic in a group. Its line is on the message that began it
//! ([`crate::crew::rooms::store`], `topic`). Each member gets a new chat at its
//! first turn of the topic and not before, so whoever is still on older work ends
//! it where it began. What is left of older work after that runs in the new chat
//! and is told what it was asked.

use super::{Outcome, RoomsEngine};
use crate::acp::config::SessionId;
use crate::crew::another_ai::is_busy;
use crate::crew::place::Place;
use crate::crew::rooms::model::{Turn, Wait, Waiting};
use crate::crew::rooms::text::{topic_block, Topic};
use crate::crew::MemberId;

impl RoomsEngine {
    /// The chat of `member` in `place` when it is from before the topic of
    /// `turn`. The turn waits while something still works there: a helper brings
    /// what it was sent for, and a question gets its answer.
    pub(super) async fn chat_before_topic(
        &self,
        turn: &Turn,
        member: &MemberId,
        place: &Place,
    ) -> Result<Option<SessionId>, Outcome> {
        let crew = self.crew.state();
        let chat = crew
            .member(member.as_str())
            .and_then(|member| crew.chat_in(member, place));
        let Some(chat) = chat.filter(|_| turn.group_id.is_some()) else {
            return Ok(None);
        };
        let is_before = self.store.is_before_topic(turn, chat).map_err(|error| {
            log::warn!(
                "[crew-rooms] the topic of turn {} is not known: {error}",
                turn.id
            );
            Outcome::Wait(Waiting::Busy.into())
        })?;
        if !is_before {
            return Ok(None);
        }
        if self.sink.open_root(chat).is_some() || is_busy(&self.acp, chat).await {
            return Err(Outcome::Wait(Wait::for_place(Some(place.clone()))));
        }
        Ok(Some(SessionId(chat.to_string())))
    }

    /// What `chat` is told of the topic of `turn`, once. Empty without one.
    pub(super) fn topic_text(&self, turn: &Turn, chat: &str) -> rusqlite::Result<String> {
        let last = self.store.last_before_topic(turn, chat)?;
        Ok(last.map_or_else(String::new, |last| {
            let last: Vec<_> = last
                .iter()
                .map(|(by, said)| (by.clone(), said.as_str()))
                .collect();
            format!("{}\n", topic_block(Topic::Begins, &last))
        }))
    }
}
