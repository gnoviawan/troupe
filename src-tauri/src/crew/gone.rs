//! Deleting the chats of a group that is gone. The save that takes the group
//! off the record marks them; then this deletes each chat and only after that
//! its row. So a turn that still runs keeps its gate until its agent stopped,
//! and what a stopped host left is found again at the next start. The rooms'
//! clean-up starts it, and again every round while a chat is left.

use std::sync::Arc;

use super::store::CrewStore;
use crate::acp::chat_turn::live_owner;
use crate::acp::config::SessionId;
use crate::acp::{AcpManager, SessionPersistenceError};
use crate::logging::redact_session_id;
use crate::web::watch::publish_chat_history;
use crate::web::WsRelaySink;

/// Delete every chat that is marked gone. One that fails keeps its row.
pub(super) async fn delete_gone_chats(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    store: &Arc<CrewStore>,
) {
    for chat in store.gone_chats() {
        let name = redact_session_id(&chat);
        // The sub-agents first: what they do next is still asked about while
        // the row is there.
        if let Some(engine) = crate::acp::orchestrator::installed() {
            engine.chat_closed(&chat).await;
        }
        let deleted = match acp.persistence() {
            Some(persistence) => acp.delete_persisted_session(&persistence, &chat).await,
            None => Err(SessionPersistenceError::SessionNotFound),
        };
        match deleted {
            Ok(()) => {}
            // Deleted before the host stopped, or never saved.
            Err(SessionPersistenceError::SessionNotFound) => {
                if let Some(agent) = live_owner(acp, &SessionId(chat.clone())).await {
                    let _ = acp.kill(&agent).await;
                }
                store.requests.chat_deleted(&chat);
            }
            Err(error) => {
                log::warn!("[crew] chat {name} of a deleted group is left: {error}");
                continue;
            }
        }
        relay.forget_session(&chat).await;
        if let Err(error) = store.forget_gone_chat(&chat) {
            log::warn!("[crew] the row of deleted chat {name} is left: {error}");
            continue;
        }
        publish_chat_history(relay, &[chat.as_str()]);
        log::info!("[crew] deleted chat {name} of a deleted group");
    }
}

#[cfg(test)]
#[path = "gone_tests.rs"]
mod gone_tests;
