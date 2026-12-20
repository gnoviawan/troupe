//! The empty-chat discard after a first-send restart (#2529): delete a chat only while it
//! still has no message, so a turn another client sent in the meantime is never lost.

use super::AcpManager;
use crate::acp::session_persistence::{SessionPersistence, SessionPersistenceError};

/// What [`AcpManager::delete_persisted_session_if_empty`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyChatDiscard {
    /// The chat had no message and is gone.
    Deleted,
    /// The chat has a message (another client used it): it stays.
    Kept,
}

impl AcpManager {
    /// The empty-chat discard: deletes `session_id` only while it holds no
    /// message. The writer is drained first, so a prompt the host already
    /// accepted for the chat (from any client) counts. A chat with messages,
    /// or whose recovered log is not counted yet, is kept and reported as
    /// such; an absent one is `SessionNotFound`.
    pub async fn delete_persisted_session_if_empty(
        &self,
        persistence: &SessionPersistence,
        session_id: &str,
    ) -> Result<EmptyChatDiscard, SessionPersistenceError> {
        match persistence.flush_session(session_id).await {
            Ok(()) | Err(SessionPersistenceError::SessionNotFound) => {}
            Err(error) => return Err(error),
        }
        let metadata = persistence.metadata(session_id)?;
        // A log recovered past its saved metadata has a message count that
        // is not folded yet and may read 0 for a chat with messages.
        let uncounted = !metadata.fold_counted && metadata.last_seq > 0;
        if metadata.message_count > 0 || uncounted {
            log::info!(
                "[acp-history] empty-chat discard kept session_id={}: it has {} message(s), uncounted={uncounted}",
                crate::logging::redact_session_id(session_id),
                metadata.message_count
            );
            return Ok(EmptyChatDiscard::Kept);
        }
        self.delete_persisted_session(persistence, session_id)
            .await?;
        Ok(EmptyChatDiscard::Deleted)
    }
}

#[cfg(test)]
#[path = "discard_empty_tests.rs"]
mod tests;
