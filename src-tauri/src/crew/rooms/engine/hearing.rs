//! A message that names nobody, in a group with a lead. Everyone hears it at the
//! same moment and decides by itself whether to answer. Who has nothing to add
//! passes ([`pass`]), and the talk shows nothing of that turn. When nobody took
//! the message, the lead gets an ordinary turn on it.
//!
//! Only a person's message is heard by all. What members answer, hand on or are
//! woken for makes nobody else hear, so there are no chains.

use tokio_util::sync::CancellationToken;

use super::hand_offs::still_there;
use super::{log_turn, now, target, Outcome, RoomsEngine, Turn, TurnState};
use crate::crew::rooms::installed;
use crate::crew::rooms::model::{turn_of_chat_turn, End, Wait, Waiting, WaitsFor};
use crate::crew::rooms::{pass, text};
use crate::crew::{Answers, CrewGroup, CrewState};

/// So many hear one message at once. The others read it with their next turn.
const MAX_HEAR: usize = 8;

/// Who gets a turn on a message of `group` that names nobody, the lead first, and
/// whether each of them may pass. `None` without a lead.
pub(super) fn who_answers(
    crew: &CrewState,
    group: &CrewGroup,
    message: &str,
) -> Option<(Vec<String>, bool)> {
    let lead = group.lead.clone()?;
    if group.answers == Answers::Lead {
        return Some((vec![lead], false));
    }
    let message = message.to_lowercase();
    let mut others: Vec<(bool, &String)> = group
        .members
        .iter()
        .filter(|id| **id != lead)
        .filter_map(|id| Some((!names(&message, &crew.member(id)?.name), id)))
        .collect();
    // Keeps the group's order among equals.
    others.sort_by_key(|(is_unnamed, _)| *is_unnamed);
    let others = others.into_iter().map(|(_, id)| id.clone());
    let all: Vec<String> = std::iter::once(lead).chain(others).take(MAX_HEAR).collect();
    let is_for_all = all.len() > 1;
    Some((all, is_for_all))
}

/// Whether `name` stands as a word in `message`, which is in lower case.
fn names(message: &str, name: &str) -> bool {
    let name = name.trim().to_lowercase();
    // From Thai on, scripts have no space between words.
    let goes_on = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && c < '\u{0E00}');
    !name.is_empty()
        && message.match_indices(&name).any(|(at, found)| {
            let before = message[..at].chars().next_back();
            let after = message[at + found.len()..].chars().next();
            !goes_on(before) && !goes_on(after)
        })
}

/// Whether `turn` goes before what the host starts by itself. Who only hears a
/// message does not, or it would hold up what a person asked somebody for.
pub(super) fn goes_first(crew: &CrewState, turn: &Turn) -> bool {
    turn.is_by_person() && !only_hears(crew, turn)
}

/// Whether the member of `turn` only heard the message. Not so the lead, whose
/// answer the person counts on.
pub(super) fn only_hears(crew: &CrewState, turn: &Turn) -> bool {
    turn.may_pass && !leads(crew, turn)
}

fn leads(crew: &CrewState, turn: &Turn) -> bool {
    let group = turn.group_id.as_deref().and_then(|id| crew.group(id));
    group.is_some_and(|group| group.lead.as_deref() == Some(turn.member_id.as_str()))
}

/// Whether `turn` ends instead of waiting: its member only heard the message and
/// is paused, or has no place for it ([`crate::crew::rooms::who_first`]). Work in
/// one other place is no reason. It reads the message with its next turn. One that
/// waits for a free place on the host stays in the queue.
pub(super) fn lets_go(turn: &Turn, wait: &Wait) -> bool {
    let waits_for_member =
        wait.waiting == Waiting::Paused || matches!(wait.waits_for, Some(WaitsFor::Place(_)));
    turn.may_pass && waits_for_member
}

/// A person stopped what `chat` runs, in that chat. Call it before the turn is
/// cancelled.
pub(crate) fn stopped_in_chat(chat: &str) {
    let Some(rooms) = installed() else {
        return;
    };
    let root = rooms.sink.open_root(chat);
    let Some(id) = root.as_deref().and_then(turn_of_chat_turn) else {
        return;
    };
    let mut active = rooms.active.lock();
    if let Some(active) = active.get_mut(id) {
        active.is_stopped_there = true;
    }
}

impl RoomsEngine {
    /// Ends the queued `turn` of a member that only heard the message.
    pub(super) fn let_go(&self, turn: &Turn) -> rusqlite::Result<Option<Turn>> {
        let ended = self
            .store
            .finish(&turn.id, TurnState::Queued, End::LetGo, now())?;
        if let Some(ended) = &ended {
            log_turn("let go", ended);
        }
        Ok(ended)
    }

    /// What `outcome` of one try at `turn` means, now that its member had the
    /// choice to pass. Nobody reads the word for that in any answer of a group.
    pub(super) fn decided(
        &self,
        turn: &Turn,
        cancel: &CancellationToken,
        outcome: Outcome,
    ) -> Outcome {
        let is_by_person = || {
            let active = self.active.lock();
            let active = active.get(&turn.id);
            cancel.is_cancelled() || active.is_some_and(|active| active.is_stopped_there)
        };
        match outcome {
            Outcome::Ended(End::Done(Some(reply))) if turn.group_id.is_some() => {
                let reply = pass::read(&reply);
                Outcome::Ended(if turn.may_pass && reply.is_pass {
                    End::Passed
                } else {
                    End::Done(reply.text)
                })
            }
            Outcome::Ended(End::Stopped) if turn.may_pass && !is_by_person() => {
                Outcome::Ended(End::LetGo)
            }
            Outcome::Wait(wait) if lets_go(turn, &wait) => Outcome::Ended(End::LetGo),
            other => other,
        }
    }

    /// Has the lead answer the messages that everybody passed on, or who heard
    /// them when nobody leads the group any more.
    pub(super) fn see_to_answers(&self, crew: &CrewState) -> rusqlite::Result<()> {
        let messages = self.store.heard_by_all()?;
        for heard in &messages {
            let Some(first) = heard.first() else {
                continue;
            };
            let lead = first
                .group_id
                .as_deref()
                .and_then(|id| crew.group(id)?.lead.as_deref())
                .and_then(|id| target(crew, id).ok());
            let member = lead.or_else(|| heard.iter().find_map(|turn| still_there(crew, turn)));
            if let Some(turn) = self.store.queue_answer(first, member)? {
                self.queued(&turn);
            }
        }
        if !messages.is_empty() {
            // Who waits for the answer to a message hears that it is settled.
            self.groups_changed();
        }
        Ok(())
    }

    /// What the member of `turn`, which goes to `chat`, is told of who answers the
    /// message. `None` for one that was asked by name or answers alone.
    pub(super) fn who_answers_text(
        &self,
        turn: &Turn,
        chat: &str,
        crew: &CrewState,
        group: Option<&CrewGroup>,
    ) -> rusqlite::Result<Option<String>> {
        let Some(group) = group else {
            return Ok(None);
        };
        if turn.may_pass {
            let others = self.store.also_asked(turn, chat)?;
            return Ok(Some(text::hears_block(
                group,
                crew,
                &turn.member_id,
                &others,
            )));
        }
        let has_to = self.store.has_to_answer(turn)?;
        Ok(has_to.then(|| text::nobody_answered(leads(crew, turn))))
    }
}
