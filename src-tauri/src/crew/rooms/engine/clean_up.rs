//! What a change of the crew ends: the work, entries and members' chats of a
//! group that is gone, the turns of a member who was let go, and what still
//! works for a chat that is over. The change itself is saved already, so what
//! could not be done here is done again every round.
//!
//! A chat is over when its member left the group or was let go, or when a newer
//! one took its place, as with another AI. Nobody can write there. So its agent
//! and its sub-agents stop: they would work for a report that nobody reads, do
//! again what the newer chat does, and what they ask could not be found. A turn
//! that the group still waits for is not cut off when its member only left the
//! group; it ends and is posted first.

use std::collections::HashSet;
use std::sync::Arc;

use super::{hired, End, RoomsEngine, Scope};
use crate::acp::AcpManager;
use crate::crew::gone::delete_gone_chats;
use crate::crew::rooms::model::RoomError;
use crate::crew::rooms::works::send_works;
use crate::crew::seats::ended_chats;
use crate::crew::{CrewError, CrewState};
use crate::logging::redact_session_id;

/// Ends what works for `chat`, its helpers and what they ask too. It can still be
/// read, and be opened again when it is not over.
pub(super) async fn stop_all_in(acp: &AcpManager, chat: &str) {
    if let Some(engine) = crate::acp::orchestrator::installed() {
        engine.chat_closed(chat).await;
    }
    acp.end_chat(chat).await;
    log::info!(
        "[crew-rooms] stopped what worked for chat {}",
        redact_session_id(chat)
    );
}

impl RoomsEngine {
    /// Does again what a crew change could not. Answers whether nothing of it
    /// is left.
    pub(super) fn clean_up(self: &Arc<Self>) -> bool {
        let all_cleared = {
            let mut uncleared = self.uncleared.lock();
            let groups: Vec<String> = uncleared.iter().cloned().collect();
            for group in groups {
                self.clear_group(&mut uncleared, &group);
            }
            uncleared.is_empty()
        };
        let no_chat_left = self.delete_gone_chats();
        let nothing_left_to_stop = self.stop_ended_chats();
        let no_file_left = self.remove_files_beside();
        let no_work_left = self.end_works_left();
        let no_words_left = self.forget_unseen(&self.crew.state());
        self.end_let_go()
            && all_cleared
            && no_chat_left
            && nothing_left_to_stop
            && no_file_left
            && no_work_left
            && no_words_left
    }

    /// Keeps the chats that ended with this change of the crew.
    pub(super) fn note_ended_chats(&self, crew: &CrewState) {
        let now = ended_chats(crew);
        let before = std::mem::replace(&mut *self.ended.lock(), now.clone());
        let mut to_stop = self.to_stop.lock();
        // The member is back in the group.
        to_stop.retain(|chat| now.contains(chat));
        to_stop.extend(now.difference(&before).cloned());
    }

    /// Stops what still works for the chats that ended. Answers whether none is
    /// left that a turn runs in.
    fn stop_ended_chats(&self) -> bool {
        let Some(runtime) = self.runtime.get() else {
            return true;
        };
        let mut over = Vec::new();
        let none_left = {
            let mut to_stop = self.to_stop.lock();
            to_stop.retain(|chat| {
                let stays = self.sink.is_waited_for(chat);
                if !stays {
                    over.push(chat.clone());
                }
                stays
            });
            to_stop.is_empty()
        };
        for chat in over {
            self.stop_late(&chat);
            let acp = Arc::clone(&self.acp);
            runtime.spawn(async move { stop_all_in(&acp, &chat).await });
        }
        none_left
    }

    /// The group shows late work of `chat` as stopped then, and not as failed.
    pub(super) fn stop_late(&self, chat: &str) {
        if let Some(entry) = self.sink.late(chat).and_then(|late| late.entry) {
            if let Err(error) = self.stop(Scope::Turn(&entry)) {
                log::warn!("[crew-rooms] late work of a chat is left: {error}");
            }
        }
    }

    /// Deletes the chats of groups that are gone in the background: stopping
    /// an agent takes a moment, and nothing waits for it. Answers whether none
    /// is left.
    fn delete_gone_chats(&self) -> bool {
        if self.crew.gone_chats().is_empty() {
            return true;
        }
        let Some(runtime) = self.runtime.get() else {
            return false;
        };
        let mut deleting = self.deleting.lock();
        if deleting.as_ref().is_none_or(|task| task.is_finished()) {
            let acp = Arc::clone(&self.acp);
            let relay = Arc::clone(&self.relay);
            let crew = Arc::clone(&self.crew);
            *deleting = Some(runtime.spawn(async move {
                delete_gone_chats(&acp, &relay, &crew).await;
            }));
        }
        false
    }

    /// Whether the group holds nothing of an earlier one with its id.
    pub(super) fn is_cleared(&self, group: &str) -> bool {
        let mut uncleared = self.uncleared.lock();
        !uncleared.contains(group) || self.clear_group(&mut uncleared, group)
    }

    /// Stops the work of a group that is gone and deletes its entries.
    /// Answers whether it worked; `uncleared` keeps the group until it does, and
    /// nobody reads them meanwhile.
    pub(super) fn clear_group(&self, uncleared: &mut HashSet<String>, group: &str) -> bool {
        self.store.hide_group(group);
        let gone = self
            .end_open(Scope::Group(group), |_| Some(End::Stopped))
            .and_then(|_| self.store.forget_works(group))
            .map(|works| send_works(&self.relay, &self.store, &[], works))
            .and_then(|()| self.store.delete_group(group));
        match gone {
            Ok(entries) => {
                log::info!("[crew-rooms] cleared {entries} entries of group {group}");
                uncleared.remove(group);
                true
            }
            Err(error) => {
                log::warn!("[crew-rooms] entries of {group} are left: {error}");
                uncleared.insert(group.to_string());
                false
            }
        }
    }

    /// What was just stored for a group that was deleted meanwhile goes.
    pub(super) fn keep_only_in_a_group(&self, group: &str) -> Result<(), RoomError> {
        if self.crew.state().group(group).is_some() {
            return Ok(());
        }
        self.clear_group(&mut self.uncleared.lock(), group);
        // The look that followed the deletion may be over.
        self.wake();
        Err(CrewError::UnknownGroup(group.to_string()).into())
    }

    /// Ends the open turns of members who were let go.
    pub(super) fn end_let_go(&self) -> bool {
        // The crew is read after the turns: one made for a new hire has it.
        let ended = self.end_open(Scope::All, |turn| {
            hired(&self.crew.state(), turn)
                .is_none()
                .then_some(End::Failed("member_gone"))
        });
        if let Err(error) = &ended {
            log::warn!("[crew-rooms] turns of a let-go member are left: {error}");
        }
        ended.is_ok()
    }
}
