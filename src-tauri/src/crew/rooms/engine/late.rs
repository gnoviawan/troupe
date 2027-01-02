//! What a member does in a group's chat once the turn it was for has ended: a
//! sub-agent reported, the user sent an edited draft, the turn took longer than
//! the group waits, or the agent woke up by itself. The words would only be in
//! a chat that no list shows, so they get an entry of their own at the end of
//! the group (`Turn::follows`).
//!
//! The entry is made with the first words, approval or question. A wake that
//! ends without any leaves nothing in the group, unless a routine's run ends
//! with it.

use std::sync::Arc;

use super::{hire, log_turn, now, Outcome, RoomsEngine, Tried};
use crate::crew::made::TurnsOf;
use crate::crew::rooms::installed;
use crate::crew::rooms::model::{turn_of_chat_turn, End, Target, Turn};
use crate::crew::rooms::pass::{self, Reply};
use crate::crew::rooms::sink::{EndedLate, How, LateWork};
use crate::crew::rooms::store::{Late, Scope};

/// The entry of a group that shows what `chat` asks the user now, when that is
/// not the one of the turn the request is for. It is made when it is missing.
#[must_use]
pub fn shown_in(chat: &str) -> Option<String> {
    installed()?.late_entry(chat)
}

impl RoomsEngine {
    /// Whether `chat` is one that a member has for a group.
    pub(in crate::crew::rooms) fn is_groups(&self, chat: &str) -> bool {
        let place = self.crew.place_of(chat);
        place.is_some_and(|place| place.group().is_some())
    }

    /// The entry that shows the late work of `chat`. `None` when it does none,
    /// and when the chat is over or its member is gone.
    pub(in crate::crew::rooms) fn late_entry(&self, chat: &str) -> Option<String> {
        let _one_at_a_time = self.showing.lock();
        let late = self.sink.late(chat)?;
        if late.entry.is_some() {
            return late.entry;
        }
        let entry = self.show(&late)?;
        if !self.sink.show_late(&late, &entry) {
            // It was over in that moment, and its end found no entry.
            self.end_entry(entry, End::Stopped);
            return None;
        }
        Some(entry)
    }

    /// Makes the entry of `late`. Not for a chat that is over: its group may
    /// have been made anew under the same id, and what its agent still says
    /// until it is stopped belongs to nobody.
    fn show(&self, late: &LateWork) -> Option<String> {
        if self.crew.is_over(&late.chat) {
            return None;
        }
        let place = self.crew.place_of(&late.chat)?;
        let group = place.group()?;
        let member = self.crew.member_working_in(&late.chat)?;
        self.crew.state().group(group)?;
        let follows = self
            .goes_on_from(late)
            .filter(|turn| turn.group_id.as_deref() == Some(group));
        let new = Late {
            group,
            member: Target {
                hire: hire(&member),
                name: member.name,
                member_id: member.id,
            },
            follows: follows.as_ref(),
            chat: &late.chat,
            chat_turn: &late.turn,
        };
        match self.store.open_late(new, now()) {
            Ok(turn) => {
                log_turn("shows late work", &turn);
                self.send_changes(std::slice::from_ref(&turn));
                Some(turn.id)
            }
            Err(error) => {
                log::warn!("[crew-rooms] late work was not saved: {error}");
                None
            }
        }
    }

    /// The turn whose work `late` goes on with.
    fn goes_on_from(&self, late: &LateWork) -> Option<Turn> {
        let began = super::in_chat::before_edit(late.works_for.clone());
        let id = turn_of_chat_turn(&began)?;
        self.store.turn(id).ok().flatten()
    }

    /// Whether the run of a routine ends with `late`. It gets an entry then also
    /// without words, because the person hears how a run ended.
    fn ends_long_run(&self, late: &LateWork) -> bool {
        let turn = self.goes_on_from(late);
        turn.is_some_and(|turn| self.is_outlived_run(&turn))
    }

    /// Ends the entries of the late work that is over. What was said only now
    /// gets its entry here.
    pub(super) fn end_late(self: &Arc<Self>) {
        for ended in self.sink.take_ended_late() {
            tokio::spawn(Arc::clone(self).save_late(ended));
        }
    }

    async fn save_late(self: Arc<Self>, ended: EndedLate) {
        let EndedLate { work, mut how } = ended;
        if self.crew.is_over(&work.chat) {
            how = How::Cancelled;
        }
        let said = match how {
            How::Done => self.said_late(&work).await,
            _ => None,
        };
        let is_pass = said.as_ref().is_some_and(|said| said.is_pass);
        let said = said.and_then(|said| said.text);
        let entry = match (work.entry.clone(), &said) {
            (Some(entry), _) => entry,
            (None, None) if !self.ends_long_run(&work) => return,
            (None, _) => match self.show(&work) {
                Some(entry) => entry,
                None => return,
            },
        };
        if is_pass && said.is_none() {
            let turns = TurnsOf::one(&work.chat, &work.turn);
            self.look_for_more_in(&entry, &turns).await;
        }
        let end = match how {
            // It said something before, used a tool, and has nothing to add.
            How::Done if is_pass && said.is_none() => End::Passed,
            How::Done => End::Done(said),
            How::Cancelled => End::Stopped,
            How::Failed if self.is_shutting_down() => End::Failed("host_stopped"),
            How::Failed => End::Failed("turn_failed"),
            How::InCircles(times) => End::InCircles(times),
            How::MoveFailed => End::Failed(super::moves::MOVE_FAILED),
        };
        self.end_entry(entry, end);
    }

    /// The words of late work. An agent that went on by itself wrote them into
    /// the turn before, right behind what the group has of that already.
    async fn said_late(&self, work: &LateWork) -> Option<Reply> {
        let said = self.reply(&work.chat, work.turn.clone()).await?;
        if !work.unprompted {
            return Some(pass::read(&said));
        }
        let posted = match self.sink.told(&work.chat, &work.turn) {
            Some(told) => Some(told),
            None => {
                let member = self.crew.member_of_chat(&work.chat)?;
                let posted = self.store.last_said(member.as_str(), &work.chat);
                posted
                    .inspect_err(|error| {
                        log::warn!("[crew-rooms] late words are left out: {error}");
                    })
                    .ok()?
            }
        };
        self.sink.set_told(&work.chat, &work.turn, &said);
        // What the group has is without the sign of a reaction before it.
        let behind = |posted: &str| {
            let at = said.find(posted)?;
            pass::shows_nothing(&said[..at]).then(|| &said[at + posted.len()..])
        };
        let new = posted
            .as_deref()
            .and_then(behind)
            .unwrap_or(&said)
            .trim_start();
        (!new.is_empty()).then(|| pass::read(new))
    }

    fn end_entry(&self, entry: String, end: End) {
        let tried = Tried {
            turn: entry,
            chat: None,
            outcome: Outcome::Ended(end),
            at: now(),
        };
        let saved = self.save(&tried);
        self.settle(tried, saved);
    }

    /// Whether `scope` has the entry of what `chat` does late now.
    pub(super) fn is_late_in_scope(&self, chat: &str, scope: Scope<'_>) -> rusqlite::Result<bool> {
        let Some(entry) = self.sink.late(chat).and_then(|late| late.entry) else {
            return Ok(false);
        };
        let turn = self.store.turn(&entry)?;
        turn.map_or(Ok(false), |turn| self.store.is_in(scope, &turn))
    }
}
