//! A new topic in a group. Its line is on the message that began it
//! ([`crate::crew::rooms::store`], `topic`). Each member gets a new chat at its
//! first turn of the topic and not before, so whoever is still on older work ends
//! it where it began. What is left of older work after that runs in the new chat
//! and is told what it was asked.
//!
//! The first turn of a topic waits while something still works in the chat before
//! it. A person ends that with Stop on the turn that waits, on the message or on
//! what that member did there before, and with Try again.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use super::clean_up::stop_all_in;
use super::{Outcome, RoomsEngine, Scope};
use crate::acp::config::SessionId;
use crate::crew::another_ai::{has_command_left, is_busy};
use crate::crew::place::Place;
use crate::crew::rooms::model::{Turn, Wait, Waiting};
use crate::crew::rooms::text::{topic_block, Topic};

/// How long a stopped turn has to end before the chat it runs in is left alone.
const ENDS_WITHIN: Duration = Duration::from_secs(10);
const LOOKS_EVERY: Duration = Duration::from_millis(100);

/// The chat of a member that its first turn of a topic leaves behind.
pub(super) struct BeforeTopic {
    pub(super) chat: SessionId,
    /// A command that was left running there is stopped with it, or was when a
    /// person ended what the topic waited for.
    pub(super) runs_command: bool,
}

impl RoomsEngine {
    /// The chat of the member of `turn` in `place` when it is from before the
    /// topic of that turn. The turn waits while something still works there: a
    /// helper brings what it was sent for, and a question gets its answer.
    pub(super) async fn leaves_for_topic(
        &self,
        turn: &Turn,
        place: &Place,
    ) -> Result<Option<BeforeTopic>, Outcome> {
        let chat = self.chat_before_topic(turn).map_err(|error| {
            log::warn!(
                "[crew-rooms] the topic of turn {} is not known: {error}",
                turn.id
            );
            Outcome::Wait(Waiting::Busy.into())
        })?;
        let Some(chat) = chat else {
            return Ok(None);
        };
        if self.sink.open_root(&chat).is_some() || is_busy(&self.acp, &chat).await {
            return Err(Outcome::Wait(Wait::for_place(Some(place.clone()))));
        }
        let was_stopped = self.commands_ended.lock().contains(&chat);
        Ok(Some(BeforeTopic {
            runs_command: was_stopped || has_command_left(&self.acp, &chat).await,
            chat: SessionId(chat),
        }))
    }

    /// The chat its member has where `turn` runs, when that is from before the
    /// topic of the turn.
    fn chat_before_topic(&self, turn: &Turn) -> rusqlite::Result<Option<String>> {
        let Some(id) = turn.group_id.clone() else {
            return Ok(None);
        };
        let crew = self.crew.state();
        let chat = crew
            .member(&turn.member_id)
            .and_then(|member| crew.chat_in(member, &Place::Group { id }));
        match chat {
            Some(chat) if self.store.is_before_topic(turn, chat)? => Ok(Some(chat.to_string())),
            _ => Ok(None),
        }
    }

    /// Stops `scope` because the person said so, and what keeps a new topic of its
    /// members waiting. A helper whose end never comes would hold it for a day.
    pub(super) fn stop_by_person(&self, scope: Scope<'_>) -> rusqlite::Result<usize> {
        let mut turns = self.store.open_turns(scope)?;
        if let Scope::Turn(id) = scope {
            turns.extend(self.store.turn(id)?);
        }
        // Before the turns end: the next look would have the lead answer.
        let let_be = match scope {
            Scope::Request(message) => self.store.let_be(message),
            _ => Ok(()),
        };
        let stopped = self.stop(scope);
        self.lets_topics_begin(&turns);
        let_be.and(stopped)
    }

    /// Ends what still works in the chats that the members of `turns` have from
    /// before a topic, when a turn of it waits for that or was one of `turns`.
    /// Work that is queued for such a chat goes first, and nothing ends then.
    pub(super) fn lets_topics_begin(&self, turns: &[Turn]) {
        let mut chats = BTreeSet::new();
        for turn in turns {
            match self.waits_to_be_left(turn) {
                Ok(chat) => chats.extend(chat),
                Err(error) => log::warn!(
                    "[crew-rooms] what turn {} kept waiting is not known: {error}",
                    turn.id
                ),
            }
        }
        let (Some(runtime), Some(engine)) = (self.runtime.get(), self.sink.engine()) else {
            return;
        };
        for chat in chats {
            let engine = Arc::clone(&engine);
            runtime.spawn(async move { engine.ends_before_topic(&chat).await });
        }
    }

    fn waits_to_be_left(&self, turn: &Turn) -> rusqlite::Result<Option<String>> {
        let Some(group) = &turn.group_id else {
            return Ok(None);
        };
        let mut chat = self.chat_before_topic(turn)?;
        for open in self.store.open_turns(Scope::Group(group))? {
            if open.member_id != turn.member_id {
                continue;
            }
            let Some(left) = self.chat_before_topic(&open)? else {
                return Ok(None);
            };
            chat = Some(left);
        }
        Ok(chat)
    }

    async fn ends_before_topic(&self, chat: &str) {
        let ends = async {
            while self.sink.is_waited_for(chat) {
                tokio::time::sleep(LOOKS_EVERY).await;
            }
        };
        if tokio::time::timeout(ENDS_WITHIN, ends).await.is_err() {
            log::info!("[crew-rooms] a new topic still waits for a turn before it");
            return;
        }
        // The first turn of the topic says so. Nothing of it is left by then.
        if has_command_left(&self.acp, chat).await {
            self.commands_ended.lock().insert(chat.to_string());
        }
        self.stop_late(chat);
        stop_all_in(&self.acp, chat).await;
        self.wake();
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
