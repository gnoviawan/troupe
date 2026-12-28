//! What was asked and answered in one chat, turn by turn.

use std::sync::Arc;

use serde_json::Value;

use super::{is_prompt, load, turn_of_prompt, ReadChatError};
use crate::acp::host_mcp::read_chat::{chat_from_records, Names, Role};
use crate::acp::session_persistence::{
    PersistedEventRecord, SessionMetadata, SessionPersistence, SessionPersistenceError,
};

/// One prompt of a chat and what its agent said last before the next one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Talk {
    /// The seq of the prompt.
    pub seq: u64,
    pub turn: Option<String>,
    /// The `origin.kind` of the prompt, when the host sent it for something.
    pub origin: Option<String>,
    /// When it was asked (epoch ms).
    pub at: u64,
    pub asked: String,
    pub said: Option<String>,
}

/// The talks of `chat_id` alone, oldest first. No agent switch is followed.
pub async fn talks(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
) -> Result<Vec<Talk>, ReadChatError> {
    let chat = match load(persistence, chat_id).await {
        Ok(chat) => chat,
        Err(SessionPersistenceError::SessionNotFound) => return Err(ReadChatError::NotFound),
        Err(error) => return Err(ReadChatError::Failed(error.to_string())),
    };
    tokio::task::spawn_blocking(move || talks_of(&chat.metadata, &chat.records))
        .await
        .map_err(|error| ReadChatError::Failed(error.to_string()))
}

fn talks_of(metadata: &SessionMetadata, records: &[PersistedEventRecord]) -> Vec<Talk> {
    let starts: Vec<usize> = (0..records.len())
        .filter(|at| is_prompt(&records[*at]))
        .collect();
    let ends = starts.iter().skip(1).copied().chain([records.len()]);
    let turns = starts.iter().copied().zip(ends);
    turns
        .map(|(start, end)| {
            let prompt = &records[start];
            let messages =
                chat_from_records(metadata, &records[start..end], Names::default()).messages;
            let body = |role: Role| {
                let with_words = |body: &String| !body.trim().is_empty();
                let of_role = messages.iter().rev().filter(move |said| said.role == role);
                of_role.map(|said| said.body.clone()).find(with_words)
            };
            let origin = prompt.payload.pointer("/origin/kind");
            Talk {
                seq: prompt.seq,
                turn: turn_of_prompt(prompt).map(str::to_string),
                origin: origin.and_then(Value::as_str).map(str::to_string),
                at: prompt.recorded_at,
                asked: body(Role::User).unwrap_or_default(),
                said: body(Role::Assistant),
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "talks_tests.rs"]
mod tests;
