//! What a change of the crew ends: the work, entries and members' chats of a
//! group that is gone, and the turns of a member who was let go. The change
//! itself is saved already, so what could not be done here is done again every
//! round.

use std::collections::HashSet;
use std::sync::Arc;

use super::{hired, End, RoomsEngine, Scope};
use crate::crew::gone::delete_gone_chats;

impl RoomsEngine {
    /// Does again what a crew change could not. Answers whether nothing of it
    /// is left.
    pub(super) fn clean_up(&self) -> bool {
        let all_cleared = {
            let mut uncleared = self.uncleared.lock();
            let groups: Vec<String> = uncleared.iter().cloned().collect();
            for group in groups {
                self.clear_group(&mut uncleared, &group);
            }
            uncleared.is_empty()
        };
        let no_chat_left = self.delete_gone_chats();
        self.end_let_go() && all_cleared && no_chat_left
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
    /// Answers whether it worked; `uncleared` keeps the group until it does.
    pub(super) fn clear_group(&self, uncleared: &mut HashSet<String>, group: &str) -> bool {
        let gone = self
            .end_open(Scope::Group(group), |_| Some(End::Stopped))
            .and_then(|_| self.store.delete_group(group));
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
