//! How the chat lists show a crew chat.
//!
//! A member's home chat is stored as a quick chat with no folder of its own
//! (`SessionPersistence::register_home_session`), so a client that filters by
//! `kind` would list it under Quick chats. It belongs to Crew, so the lists
//! the host sends say `kind: "crew"` and name no project. Both are needed: a
//! client that does not know the kind lists a chat filed under the unassigned
//! project as an older chat.
//!
//! Only the list says so. The stored record, and the chat a client opens by
//! id, stay a quick chat: an older host cannot read an unknown stored kind.
//! The crew record decides, so chats opened before this rule are covered.
//!
//! The chat of a member who was let go has no Crew page any more. It is
//! listed as the quick chat it is stored as, so the user can still reach it.

use std::collections::BTreeSet;
use std::path::Path;

use super::chat::used;
use super::reopen::ChatOwner;
use super::store::{CrewStore, CrewView};
use crate::acp::session_persistence::SessionKind;
use crate::acp::{SessionIndexEntry, SessionPersistence};

impl CrewStore {
    /// The session index as the chat lists get it.
    #[must_use]
    pub fn list_sessions(&self, persistence: &SessionPersistence) -> Vec<SessionIndexEntry> {
        let mut entries = persistence.list_sessions();
        for entry in &mut entries {
            if self.lists_in_crew(persistence, entry) {
                entry.kind = SessionKind::Crew;
                entry.project_id = None;
            }
        }
        entries
    }

    /// Whether `entry` is a member's home chat, or an unused one in the crew
    /// folder: a chat still being opened, or one a restart replaced before
    /// anybody wrote in it. A used chat no member owns (the crew record was
    /// lost) stays a quick chat, or nothing would show it.
    fn lists_in_crew(&self, persistence: &SessionPersistence, entry: &SessionIndexEntry) -> bool {
        if entry.kind != SessionKind::Quick || entry.quick_chat_id.is_some() {
            return false;
        }
        match self.chat_owner(&entry.session_id) {
            Some(ChatOwner::Member { .. }) => true,
            Some(ChatOwner::LetGo { .. }) => false,
            None => {
                self.homes().holds_path(Path::new(&entry.cwd))
                    && persistence
                        .metadata(&entry.session_id)
                        .is_ok_and(|metadata| !used(&metadata))
            }
        }
    }
}

/// The session index as every chat list gets it, on a host with or without
/// Crew.
#[must_use]
pub fn list_sessions(persistence: &SessionPersistence) -> Vec<SessionIndexEntry> {
    match super::installed() {
        Some(store) => store.list_sessions(persistence),
        None => persistence.list_sessions(),
    }
}

/// The chats of let-go members in `view`.
pub(super) fn let_go_chats(view: &CrewView) -> BTreeSet<String> {
    view.state
        .retained_chats
        .iter()
        .map(|kept| kept.chat_id.clone())
        .collect()
}

#[cfg(test)]
#[path = "listing_tests.rs"]
pub(crate) mod listing_tests;
