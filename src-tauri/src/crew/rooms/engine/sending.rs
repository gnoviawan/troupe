//! What people post in a group, and what they have tried again.

use super::hearing::who_answers;
use super::{hand_offs, log_turn, now, target, RoomsEngine};
use crate::crew::rooms::files::stand_in;
use crate::crew::rooms::model::{
    Entry, NewTurn, RoomError, Target, Turn, TurnState, Wrote, MAX_MENTIONS, MAX_MESSAGE_BYTES,
};
use crate::crew::rooms::store::Sent;
use crate::crew::rooms::watch;
use crate::crew::CrewError;

impl RoomsEngine {
    /// [`Self::send_message`] with nothing else.
    #[cfg(test)]
    pub fn send(
        &self,
        group_id: &str,
        text: &str,
        mentions: &[String],
        command: Option<&str>,
    ) -> Result<Vec<Entry>, RoomError> {
        self.send_message(Wrote {
            group: group_id,
            text,
            mentions,
            command,
            ..Wrote::default()
        })
    }

    /// Posts a person's message and queues a turn for everyone it is for: those
    /// it mentions, or else all who hear it ([`who_answers`]). Answers the message and its
    /// turns, also when its command posted them before.
    pub fn send_message(&self, wrote: Wrote<'_>) -> Result<Vec<Entry>, RoomError> {
        let (group_id, command) = (wrote.group, wrote.command);
        // Before any refusal: the group may have changed since.
        if let Some(command) = command {
            let sent = self.store.sent(group_id, command)?;
            if !sent.is_empty() || self.store.is_taken_back(command)? {
                return Ok(sent);
            }
        }
        self.crew.writable()?;
        if !self.is_open() {
            return Err(RoomError::Unavailable);
        }
        let crew = self.crew.state();
        let group = crew
            .group(group_id)
            .ok_or_else(|| CrewError::UnknownGroup(group_id.to_string()))?;
        if group.archived {
            return Err(RoomError::Archived);
        }
        let text = wrote.text.trim();
        if text.is_empty() && wrote.files.is_empty() {
            return Err(RoomError::Invalid("the message is empty".to_string()));
        }
        if text.len() > MAX_MESSAGE_BYTES {
            return Err(RoomError::Invalid(format!(
                "a message may hold {MAX_MESSAGE_BYTES} bytes"
            )));
        }
        let mut mentioned: Vec<String> = Vec::new();
        for id in wrote.mentions {
            if !group.members.contains(id) {
                return Err(RoomError::Invalid(
                    "a mentioned member is not in the group".to_string(),
                ));
            }
            if !mentioned.contains(id) {
                mentioned.push(id.clone());
            }
        }
        if mentioned.len() > MAX_MENTIONS {
            return Err(RoomError::Invalid(format!(
                "a message may mention {MAX_MENTIONS} members"
            )));
        }
        let (answering, is_for_all) = if mentioned.is_empty() {
            who_answers(&crew, group, text).ok_or(RoomError::NeedsMention)?
        } else {
            (mentioned.clone(), false)
        };
        let targets = answering
            .iter()
            .map(|id| target(&crew, id))
            .collect::<Result<Vec<_>, _>>()?;
        if !self.is_cleared(group_id) {
            return Err(RoomError::Unavailable);
        }

        let files = self.files_to_send(group_id, wrote.files)?;
        let only_files = text.is_empty();
        let words = if only_files {
            stand_in(&files)
        } else {
            text.to_string()
        };
        let sent = Sent {
            group: group_id,
            text: &words,
            mentions: &mentioned,
            files: &files,
            only_files,
            command,
            via: wrote.via,
            routine: None,
            new_topic: wrote.new_topic,
            of_ai: wrote.of_ai,
            is_for_all,
        };
        self.put_in(sent, targets)
    }

    /// Stores `sent` with a queued turn for each of `targets`.
    pub(super) fn put_in(
        &self,
        sent: Sent<'_>,
        targets: Vec<Target>,
    ) -> Result<Vec<Entry>, RoomError> {
        let group_id = sent.group;
        let entries = self.store.post_message(sent, targets, now())?;
        self.keep_only_in_a_group(group_id)?;
        for entry in &entries {
            if let Entry::Turn(turn) = entry {
                log_turn("queued", turn);
            }
        }
        let ids: Vec<String> = entries.iter().map(|entry| entry.id().to_string()).collect();
        watch::send_entries(&self.relay, &self.store, group_id, &ids);
        self.groups_changed();
        self.wake();
        Ok(entries)
    }

    /// Queues the work of a turn that failed or was stopped again. Answers the
    /// new turn, also when `command` queued it before.
    pub fn retry(&self, id: &str, command: Option<&str>) -> Result<Turn, RoomError> {
        if let Some(command) = command {
            if let Some(retried) = self.store.retried(id, command)? {
                return Ok(retried);
            }
        }
        self.crew.writable()?;
        if !self.is_open() {
            return Err(RoomError::Unavailable);
        }
        let turn = self.store.turn(id)?.ok_or(RoomError::TurnNotFound)?;
        if !matches!(turn.state, TurnState::Failed | TurnState::Stopped) {
            return Err(RoomError::TurnState(
                "only a turn that failed or was stopped can be tried again",
            ));
        }
        self.check_retry(&turn)?;
        let crew = self.crew.state();
        hand_offs::check_group(&crew, &turn)?;
        let again = NewTurn::again(&turn, target(&crew, &turn.member_id)?, command);
        let queued = self.store.queue(&again, now())?;
        if let Some(group_id) = &turn.group_id {
            self.keep_only_in_a_group(group_id)?;
        }
        log_turn("queued", &queued);
        self.send_changes(std::slice::from_ref(&queued));
        self.lets_topics_begin(std::slice::from_ref(&queued));
        self.wake();
        Ok(queued)
    }
}
