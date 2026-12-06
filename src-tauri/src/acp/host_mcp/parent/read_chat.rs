//! `ReadChat` frames: any chat on this host, in any project, rendered by
//! `host_mcp::chat_reader`. Logs carry redacted ids and counts, never titles
//! or message text.

use serde_json::Value;

use super::HostPlanServer;
use crate::acp::host_mcp::chat_reader::{read_page, ReadChatError};
use crate::acp::host_mcp::read_chat::ReadChatInput;
use crate::acp::host_mcp::FrameReply;
use crate::logging::redact_session_id;

#[cfg(test)]
pub(super) use crate::acp::host_mcp::chat_reader::names;

impl HostPlanServer {
    pub(super) async fn read_chat(
        &self,
        caller_session_id: &str,
        input: Option<ReadChatInput>,
    ) -> FrameReply {
        let caller = redact_session_id(caller_session_id);
        let Some(input) = input else {
            return FrameReply::err("a read_chat frame needs a chat_id");
        };
        let target = redact_session_id(&input.chat_id);
        let Some(persistence) = self.persistence.as_ref() else {
            log::warn!("[host-mcp] read_chat by session {caller} of chat {target} refused: no chat history");
            return FrameReply::err("chat history is not available on this Troupe host");
        };
        match read_page(persistence, &input.chat_id, input.offset, input.limit).await {
            Ok(read) => {
                log::info!(
                    "[host-mcp] read_chat by session {caller} of chat {target}: {} of {} messages",
                    read.page.returned,
                    read.total
                );
                FrameReply::ok_with(Value::String(read.page.text))
            }
            Err(ReadChatError::NotFound) => {
                log::info!("[host-mcp] read_chat by session {caller} of chat {target}: not found");
                FrameReply::err(format!(
                    "No chat with ID {} on this Troupe host.",
                    input.chat_id
                ))
            }
            Err(ReadChatError::Failed(error)) => {
                log::warn!(
                    "[host-mcp] read_chat by session {caller} of chat {target} failed: {error}"
                );
                FrameReply::err("could not read that chat's history")
            }
        }
    }
}
