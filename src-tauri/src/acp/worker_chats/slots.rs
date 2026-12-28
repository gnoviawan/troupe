//! The places a caller's worker chats hold under [`MAX_LIVE_CHILDREN`]:
//! reserved while a chat starts or reopens, then kept while its agent lives.

use std::collections::HashMap;

use super::{WorkerChatError, WorkerChats, MAX_LIVE_CHILDREN};
use crate::acp::config::SessionId;
use crate::acp::AcpManager;
use crate::logging::redact_session_id;

/// One worker chat of a caller: reserved while it starts or reopens, then
/// its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Slot {
    Starting(u64),
    /// A stopped worker chat being reopened by `send_to_chat`, shared by
    /// every concurrent send to it until the last one lets go.
    Reopening {
        id: u64,
        child: SessionId,
        holders: usize,
    },
    Started(SessionId),
}

#[derive(Default)]
pub(super) struct Children {
    next: u64,
    by_parent: HashMap<SessionId, Vec<Slot>>,
}

impl WorkerChats {
    /// Hold a place for one more worker chat of `parent`, or refuse at the cap.
    pub(super) fn reserve(
        &self,
        acp: &AcpManager,
        parent: &SessionId,
    ) -> Result<Reservation<'_>, WorkerChatError> {
        let mut children = self.children.lock();
        children.next += 1;
        let id = children.next;
        let slots = children.by_parent.entry(parent.clone()).or_default();
        retain_live(acp, slots);
        if slots.len() >= MAX_LIVE_CHILDREN {
            log::info!(
                "[worker-chats] chat {} is at its {MAX_LIVE_CHILDREN} worker chats",
                redact_session_id(&parent.0)
            );
            return Err(WorkerChatError::CapReached);
        }
        slots.push(Slot::Starting(id));
        Ok(Reservation {
            chats: self,
            parent: parent.clone(),
            id,
            started: false,
        })
    }

    /// Hold a place for reopening the stopped worker chat `child` of
    /// `parent`, or refuse at the cap. Idempotent per child: a concurrent
    /// send to the same chat shares the place already held for it.
    pub(super) fn reserve_reopen(
        &self,
        acp: &AcpManager,
        parent: &SessionId,
        child: &SessionId,
    ) -> Result<Reservation<'_>, WorkerChatError> {
        let mut children = self.children.lock();
        children.next += 1;
        let mut id = children.next;
        let slots = children.by_parent.entry(parent.clone()).or_default();
        retain_live(acp, slots);
        let mut held = false;
        for slot in slots.iter_mut() {
            match slot {
                Slot::Started(started) if *started == *child => held = true,
                Slot::Reopening {
                    id: shared,
                    child: reopening,
                    holders,
                } if *reopening == *child => {
                    *holders += 1;
                    id = *shared;
                    held = true;
                }
                _ => {}
            }
        }
        if !held {
            if slots.len() >= MAX_LIVE_CHILDREN {
                log::info!(
                    "[worker-chats] chat {} is at its {MAX_LIVE_CHILDREN} worker chats; \
                     not reopening worker chat {}",
                    redact_session_id(&parent.0),
                    redact_session_id(&child.0)
                );
                return Err(WorkerChatError::CapReached);
            }
            slots.push(Slot::Reopening {
                id,
                child: child.clone(),
                holders: 1,
            });
        }
        Ok(Reservation {
            chats: self,
            parent: parent.clone(),
            id,
            started: false,
        })
    }
}

/// Drop the places of worker chats whose agent stopped. Places still being
/// started or reopened stay.
fn retain_live(acp: &AcpManager, slots: &mut Vec<Slot>) {
    slots.retain(|slot| match slot {
        Slot::Starting(_) | Slot::Reopening { .. } => true,
        Slot::Started(child) => is_live(acp, child),
    });
}

/// A held place for one worker chat; dropped unstarted, it frees the place.
pub(super) struct Reservation<'a> {
    chats: &'a WorkerChats,
    parent: SessionId,
    id: u64,
    started: bool,
}

impl Reservation<'_> {
    pub(super) fn started(mut self, child: SessionId) {
        self.set(Some(child));
        self.started = true;
    }

    fn set(&self, child: Option<SessionId>) {
        let mut children = self.chats.children.lock();
        let Some(slots) = children.by_parent.get_mut(&self.parent) else {
            return;
        };
        let index = slots.iter().position(|slot| match slot {
            Slot::Starting(id) | Slot::Reopening { id, .. } => *id == self.id,
            Slot::Started(_) => false,
        });
        // A send that shared another send's reopen place may finish first:
        // the reopened chat is counted once either way.
        let counted = child
            .as_ref()
            .is_some_and(|child| slots.contains(&Slot::Started(child.clone())));
        match (index, child) {
            (Some(index), Some(_)) if counted => {
                slots.remove(index);
            }
            (Some(index), Some(child)) => slots[index] = Slot::Started(child),
            (Some(index), None) => {
                // Another send still reopening the chat keeps the place.
                if let Slot::Reopening { holders, .. } = &mut slots[index] {
                    if *holders > 1 {
                        *holders -= 1;
                        return;
                    }
                }
                slots.remove(index);
            }
            (None, Some(child)) if !counted => slots.push(Slot::Started(child)),
            (None, _) => {}
        }
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if !self.started {
            self.set(None);
        }
    }
}

/// A live agent the host launched holds the chat.
fn is_live(acp: &AcpManager, chat: &SessionId) -> bool {
    acp.launch_recipe(chat)
        .is_some_and(|recipe| acp.agent_launch(&recipe.agent_id).is_some())
}

#[cfg(test)]
#[path = "slots_tests.rs"]
mod tests;
