//! Deleting a chat from the rail or the phone Recents sheet: what goes, the confirm's
//! words, and leaving the quick chat view when its chat goes.

use crate::State;

/// What a confirmed delete removes, and which confirm copy it reads with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeleteScope {
    /// A project chat, or any row of the phone Recents sheet: the chat and every session
    /// folded into it (`deleteConversation`), under `ChatDeleteConfirmDialog`'s copy.
    Conversation,
    /// A desktop Quick chats row: that session only (`deleteHistorySession(id)`).
    Quick,
    /// A desktop Older chats row: that session only.
    Older,
}

/// The scope of deleting `chat`; `recents` when the phone Recents sheet asked.
pub(crate) fn delete_scope(chat: &model::chats::Chat, recents: bool) -> DeleteScope {
    if recents || chat.project().is_some() {
        DeleteScope::Conversation
    } else if chat.is_quick() {
        DeleteScope::Quick
    } else {
        DeleteScope::Older
    }
}

/// The confirm's title and message per scope, in React's words (`ChatDeleteConfirmDialog`,
/// `QuickChatsGroup`, `OlderChatsGroup`).
pub(crate) fn delete_copy(chat: &model::chats::Chat, scope: DeleteScope) -> (&'static str, String) {
    match scope {
        DeleteScope::Conversation => (
            "Delete chat",
            format!("Delete “{}”? This action cannot be undone.", chat.label()),
        ),
        // `deleteTarget.title || UNTITLED_HOST_TITLE`.
        DeleteScope::Quick | DeleteScope::Older => {
            let title = if chat.title.is_empty() {
                model::chats::UNTITLED_HOST_TITLE
            } else {
                chat.title.as_str()
            };
            if scope == DeleteScope::Quick {
                (
                    "Delete quick chat",
                    format!(
                        "Delete “{title}”? Files the agent created in this chat’s folder are deleted too."
                    ),
                )
            } else {
                (
                    "Delete older chat",
                    format!(
                        "Delete “{title}”? This removes the chat record. Files in the original folder are kept."
                    ),
                )
            }
        }
    }
}

impl State {
    /// A confirmed delete of `session_id`: with [`DeleteScope::Conversation`] the chat and
    /// every session folded into it, read at confirm time (`deleteConversation`); otherwise
    /// that session alone, as the rail's quick and older rows do. Each goes through
    /// `deleteHistorySession`: the agent forgets it when it can, then the host deletes the
    /// history, and only then the row, its GitHub links and the tab go (`CloseChatTab`), so a
    /// refused delete keeps all three. A deleted quick chat open in the quick chat view leaves
    /// it at once, as React does.
    pub(crate) fn delete_chat(&mut self, session_id: &str, scope: DeleteScope) {
        // React's index holds every listed chat; Rune's only the ones opened here. The listed
        // rows stand in only while the members resolve and each delete reads its agent; then
        // the index goes back, so a chat it never had cannot linger in it (import reads it).
        let saved = self.chat.acp.session_index.clone();
        self.chat.acp.adopt_listed_index(&self.rail.listed);
        let ids = match scope {
            DeleteScope::Conversation => self.chat.acp.conversation_delete_ids(session_id),
            DeleteScope::Quick | DeleteScope::Older => vec![session_id.to_owned()],
        };
        log::info!("[rail] deleting a chat of {} session(s)", ids.len());
        for id in &ids {
            *self.rail.deleting.entry(id.clone()).or_default() += 1;
            self.acp_step(model::acp::Event::DeleteHistorySession(id.clone()));
        }
        self.chat.acp.session_index = saved;
        let open = match &self.new_chat.quick {
            Some(crate::new_chat::QuickView::Chat(open)) => Some(open.clone()),
            _ => None,
        };
        if open.is_some_and(|open| ids.contains(&open)) {
            self.leave_quick_view("rail.delete");
        }
    }
}

#[cfg(test)]
#[path = "rail_delete_tests.rs"]
mod tests;
