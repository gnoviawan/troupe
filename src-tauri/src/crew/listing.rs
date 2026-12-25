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
//! The opened chat says `crew: true` beside its kind, so a client that opens it
//! before it has the list does not file it under Quick chats itself.
//! The crew record decides, so chats opened before this rule are covered.
//!
//! The chat of a member who was let go has no Crew page any more. It is
//! listed as the quick chat it is stored as, so the user can still reach it.

use std::collections::BTreeSet;
use std::path::Path;

use super::chat::used;
use super::reopen::ChatOwner;
use super::store::{CrewStore, CrewView};
use crate::acp::session_payload::MaterializedSessionPayload;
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

    fn lists_in_crew(&self, persistence: &SessionPersistence, entry: &SessionIndexEntry) -> bool {
        entry.kind == SessionKind::Quick
            && entry.quick_chat_id.is_none()
            && self.is_crew_chat(persistence, &entry.session_id, &entry.cwd)
    }

    /// Whether the quick chat `chat` in `cwd` is a member's home chat, or an
    /// unused one in the crew folder: a chat still being opened, or one a
    /// restart replaced before anybody wrote in it. A used chat no member owns
    /// (the crew record was lost) stays a quick chat, or nothing would show it.
    fn is_crew_chat(&self, persistence: &SessionPersistence, chat: &str, cwd: &str) -> bool {
        match self.chat_owner(chat) {
            Some(ChatOwner::Member { .. }) => true,
            Some(ChatOwner::LetGo { .. }) => false,
            None => {
                self.homes().holds_path(Path::new(cwd))
                    && persistence
                        .metadata(chat)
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

/// Say in the `payload` of a chat opened by id whether the lists show it as a
/// crew chat.
pub fn mark_opened(persistence: &SessionPersistence, payload: &mut MaterializedSessionPayload) {
    let chat = &mut payload.metadata;
    chat.crew = chat.kind.as_deref() == Some("quick")
        && super::installed()
            .is_some_and(|store| store.is_crew_chat(persistence, &chat.id, &chat.cwd));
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
