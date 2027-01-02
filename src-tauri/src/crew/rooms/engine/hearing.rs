//! A message that names nobody, in a group with a lead. Everyone hears it at the
//! same moment and decides by itself whether to answer. Who has nothing to add
//! passes ([`pass`]), and the talk shows nothing of that turn. When nobody took
//! the message, the lead gets an ordinary turn on it.
//!
//! Only a person's message is heard by all. What members answer, hand on or are
//! woken for makes nobody else hear, so there are no chains.

use tokio_util::sync::CancellationToken;

use super::for_phone::WAITS_FOR_FILES;
use super::hand_offs::still_there;
use super::{log_turn, now, target, Outcome, RoomsEngine, Turn, TurnState};
use crate::crew::made::TurnsOf;
use crate::crew::rooms::installed;
use crate::crew::rooms::model::{turn_of_chat_turn, Cause, End, Wait, Waiting, WaitsFor};
use crate::crew::rooms::{pass, text};
use crate::crew::{Answers, CrewGroup, CrewState};

/// So many hear one message at once. The others read it with their next turn.
const MAX_HEAR: usize = 8;
/// Who is on a message of the group for longer is at work on it, and no longer
/// deciding.
const DECIDES_MS: i64 = 10 * 60 * 1000;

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

/// What `chat` runs now left something a person should see, beside words and what
/// the queue has itself: a routine or a skill it suggested, or something it did in
/// an app without asking.
pub(crate) fn left_something_in(chat: &str) {
    let Some(rooms) = installed() else {
        return;
    };
    let entry = match rooms.sink.late(chat) {
        Some(late) => late.entry,
        None => {
            let root = rooms.sink.open_root(chat);
            let id = root.as_deref().and_then(turn_of_chat_turn);
            id.map(str::to_string)
        }
    };
    if let Some(entry) = entry {
        rooms.did_more(&entry);
    }
}

impl RoomsEngine {
    /// Keeps that the running entry `turn` left something a person should see.
    pub(super) fn did_more(&self, turn: &str) {
        if let Err(error) = self.store.did_more(turn) {
            log::warn!("[crew-rooms] that turn {turn} left something was not saved: {error}");
        }
    }

    /// Looks for what `turn` left, unless `outcome` shows it in any case.
    pub(super) async fn look_for_more(&self, turn: &Turn, outcome: &Outcome) {
        let may_be_quiet = match outcome {
            Outcome::Ended(End::Done(Some(_)) | End::Stopped) | Outcome::Wait(_) => false,
            Outcome::Ended(_) => turn.may_pass,
        };
        if !may_be_quiet {
            return;
        }
        let unsaved = {
            let active = self.active.lock();
            let active = active.get(&turn.id);
            active.and_then(|active| active.unsaved.clone())
        };
        let saved = self.store.turn(&turn.id).ok().flatten();
        let taken = unsaved.or_else(|| saved?.in_chat());
        if let Some((chat, chat_turn)) = taken {
            let turns = TurnsOf::one(&chat, &chat_turn);
            self.look_for_more_in(&turn.id, &turns).await;
        }
    }

    /// Whether the running entry `turn`, whose work was in `turns`, made files or
    /// changed the notes of its member. Both are known only once the turn is over,
    /// the files a moment later.
    pub(super) async fn look_for_more_in(&self, turn: &str, turns: &TurnsOf) {
        self.files_are_known(turns, WAITS_FOR_FILES).await;
        if self.crew.made.has_rows(turns) || self.crew.remembered.changed_in(turns) {
            self.did_more(turn);
        }
    }

    /// Whether `turn` ends instead of waiting: its member only heard the message and
    /// is paused, or has no place for it ([`crate::crew::rooms::who_first`]). Work in
    /// one other place is no reason. It reads the message with its next turn. One
    /// that waits for a free place on the host stays in the queue, and so does one
    /// whose member still decides on the message before it.
    pub(super) fn lets_go(&self, turn: &Turn, wait: &Wait) -> rusqlite::Result<bool> {
        if !turn.may_pass || wait.waiting == Waiting::Paused {
            return Ok(turn.may_pass);
        }
        let has_no_place = matches!(wait.waits_for, Some(WaitsFor::Place(_)));
        Ok(has_no_place && !self.store.decides_on_another(turn, now() - DECIDES_MS)?)
    }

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
        if let Outcome::Ended(end) = &outcome {
            // The store may not have what came last, or nobody heard it as it came.
            let in_reply = || match end {
                End::Done(Some(reply)) => pass::read(reply).reaction,
                _ => None,
            };
            if let Some(emoji) = self.live().reaction(&turn.id).or_else(in_reply) {
                self.keep_reaction(&turn.id, &emoji);
            }
        }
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
            Outcome::Wait(wait) => match self.lets_go(turn, &wait) {
                Ok(true) => Outcome::Ended(End::LetGo),
                // The next look at the queue decides.
                Ok(false) | Err(_) => Outcome::Wait(wait),
            },
            other => other,
        }
    }

    /// Keeps that the member of the running `turn` put `emoji` on the message, and
    /// tells the watchers.
    pub(in crate::crew::rooms) fn keep_reaction(&self, turn: &str, emoji: &str) {
        match self.store.reacted(turn, emoji) {
            Ok(Some(turn)) => self.send_changes(&[turn]),
            Ok(None) => {}
            Err(error) => {
                log::warn!("[crew-rooms] the reaction of turn {turn} was not saved: {error}");
            }
        }
    }

    /// Whether the reaction of the lead is all the answer that `message` needs. It has
    /// no list of words for that, in any language: who led when it began was told that
    /// it ends the matter, and chose it. What reads as a question gets words in any
    /// case, because a person waits for them.
    fn is_settled(&self, message: &str) -> rusqlite::Result<bool> {
        let text = self.store.ended_by_reaction(message)?;
        Ok(text.is_some_and(|text| !text::asks(&text)))
    }

    /// Has the lead answer the messages that everybody passed on, or who heard
    /// them when nobody leads the group any more. One that the lead settled with a
    /// reaction has its answer ([`Self::is_settled`]). Clients get that turn in one
    /// change with the ends of the others, so a talk never goes down to no row for a
    /// moment.
    pub(super) fn see_to_answers(&self, crew: &CrewState) -> rusqlite::Result<()> {
        // Who ends the last turn at the same moment sends that end after this.
        let _answering = self.answering.lock();
        let messages = self.store.heard_by_all()?;
        for heard in &messages {
            let Some(first) = heard.first() else {
                continue;
            };
            let lead = first
                .group_id
                .as_deref()
                .and_then(|id| crew.group(id)?.lead.as_deref());
            let member = if self.is_settled(&first.request_id)? {
                None
            } else {
                lead.and_then(|id| target(crew, id).ok())
                    .or_else(|| heard.iter().find_map(|turn| still_there(crew, turn)))
            };
            if let Some(turn) = self.store.queue_answer(first, member)? {
                log_turn("queued", &turn);
                let mut changed = heard.clone();
                changed.push(turn);
                self.send_turns(&changed);
                self.wake();
            }
        }
        if !messages.is_empty() {
            // Who waits for the answer to a message hears that it is settled.
            self.groups_changed();
        }
        Ok(())
    }

    /// What the member of `turn`, which goes to `chat`, is told of who answers the
    /// message, and of a reaction to it.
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
            let is_lead = group.lead.as_deref() == Some(turn.member_id.as_str());
            if let Err(error) = self.store.set_ends_it(&turn.id, is_lead) {
                // Then a reaction ends nothing, and the lead is asked again.
                log::warn!(
                    "[crew-rooms] that the reaction of turn {} ends it was not saved: {error}",
                    turn.id
                );
            }
            let others = self.store.also_asked(turn, chat)?;
            return Ok(Some(text::hears_block(
                group,
                crew,
                &turn.member_id,
                &others,
            )));
        }
        if !self.store.has_to_answer(turn)? {
            let is_on_message = turn.cause == Cause::Message && turn.routine.is_none();
            return Ok(is_on_message.then(text::may_react));
        }
        let read_by = self.store.who_read(&turn.request_id)?;
        Ok(Some(text::nobody_answered(leads(crew, turn), read_by)))
    }
}
