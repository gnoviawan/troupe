//! Load any chat on this host, follow its agent-switch links and render one
//! page of it with `host_mcp::read_chat`. Shared by the `read_chat` host tool
//! and the external thread control service. Logs carry redacted ids and
//! counts, never titles or message text.

use std::sync::Arc;

use serde_json::Value;

use crate::acp::host_mcp::read_chat::{
    chat_from_records, render_page, switch_link, Message, Names, Page, Role,
};
use crate::acp::session_persistence::{
    PersistedEventRecord, SessionMetadata, SessionPersistence, SessionPersistenceError,
};
use crate::logging::redact_session_id;

mod talks;
pub use talks::{talks, Talk};

/// How many agent-switch links one read follows before it stops, so a
/// corrupt chain cannot replay every session on the host.
const MAX_LINKED_SEGMENTS: usize = 20;

/// The note of a chat that goes on in one its reader may not read.
const CONTINUES_ELSEWHERE: &str = "the chat continues in a chat that you may not read";

/// One rendered page of a chat and how many messages the chat holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadPage {
    pub page: Page,
    pub total: usize,
}

#[derive(Debug)]
pub enum ReadChatError {
    /// No chat with that id on this host.
    NotFound,
    /// The history could not be read.
    Failed(String),
}

/// Read `chat_id` and render the page that starts `offset` messages in.
pub async fn read_page(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
    offset: Option<u32>,
    limit: Option<u32>,
) -> Result<ReadPage, ReadChatError> {
    read_page_within(persistence, chat_id, offset, limit, |_| true).await
}

/// [`read_page`] for a reader that `may_read` some chats only: a chat that goes
/// on in one it may not read ends there.
pub async fn read_page_within(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
    offset: Option<u32>,
    limit: Option<u32>,
    may_read: impl Fn(&str) -> bool,
) -> Result<ReadPage, ReadChatError> {
    let target = redact_session_id(chat_id);
    let first = match load(persistence, chat_id).await {
        Ok(first) => first,
        Err(SessionPersistenceError::SessionNotFound) => return Err(ReadChatError::NotFound),
        Err(error) => return Err(ReadChatError::Failed(error.to_string())),
    };
    // A chat that switched agents continues in the linked session; pull every
    // segment before folding so the page does not stop at the switch. A chain
    // that cannot be fully read is noted on the transcript rather than passed
    // off as whole. Each segment after the first carries the switch record's
    // time so the boundary line shows when the handoff happened.
    let mut segments = vec![(0, first)];
    let mut visited: std::collections::HashSet<String> =
        [chat_id.to_string()].into_iter().collect();
    let mut continuation: Option<String> = None;
    while segments.len() < MAX_LINKED_SEGMENTS {
        let Some((linked, switch_at)) = switch_link(&segments.last().expect("non-empty").1.records)
            .filter(|(id, _)| !visited.contains(id))
        else {
            break;
        };
        if !may_read(&linked) {
            continuation = Some(CONTINUES_ELSEWHERE.to_string());
            break;
        }
        visited.insert(linked.clone());
        match load(persistence, &linked).await {
            Ok(segment) => segments.push((switch_at, segment)),
            Err(error) => {
                log::warn!(
                    "[read-chat] chat {target}: linked chat {} unreadable: {error}",
                    redact_session_id(&linked)
                );
                continuation = Some(format!(
                    "the chat continues in linked chat {linked}, which could not be read; retry or call read_chat with chat_id {linked}"
                ));
                break;
            }
        }
    }
    if continuation.is_none() {
        if let Some((next, _)) = switch_link(&segments.last().expect("non-empty").1.records)
            .filter(|(id, _)| !visited.contains(id))
        {
            continuation = Some(format!(
                "the chat's agent-switch chain exceeds {MAX_LINKED_SEGMENTS} chats; continue from chat {next} with read_chat"
            ));
        }
    }
    // The fold and render are pure CPU; keep them off the caller's runtime
    // thread so a long chat or one huge message does not starve it.
    tokio::task::spawn_blocking(move || {
        let registry = crate::web::project_registry::installed();
        let mut iter = segments.into_iter();
        let (_, first) = iter.next().expect("one segment");
        let mut stale = first.stale;
        let mut chat = chat_from_records(
            &first.metadata,
            &first.records,
            names(&first.metadata, registry.as_deref()),
        );
        let mut previous_agent = chat.agent.clone();
        for (switch_at, segment) in iter {
            let linked = chat_from_records(
                &segment.metadata,
                &segment.records,
                names(&segment.metadata, registry.as_deref()),
            );
            // A boundary line between segments so messages past a switch are
            // not attributed to the chat's first agent.
            chat.messages.push(Message {
                role: Role::Assistant,
                timestamp: switch_at,
                body: format!(
                    "--- agent switch: {} → {} (chat {}) ---",
                    previous_agent.as_deref().unwrap_or("unknown agent"),
                    linked.agent.as_deref().unwrap_or("unknown agent"),
                    linked.id
                ),
                tools: Vec::new(),
            });
            // The live end describes the chat now: status, activity and agent
            // come from the last segment while identity stays the original
            // chat's.
            chat.status = linked.status.clone();
            chat.last_activity_at = linked.last_activity_at;
            chat.agent = linked.agent.clone();
            previous_agent = linked.agent;
            chat.messages.extend(linked.messages);
            stale |= segment.stale;
        }
        if stale {
            chat.notes.push(
                "recent messages may be missing: the chat's writer could not flush its queue"
                    .to_string(),
            );
        }
        if let Some(continuation) = continuation {
            chat.notes.push(continuation);
        }
        ReadPage {
            page: render_page(&chat, offset, limit),
            total: chat.messages.len(),
        }
    })
    .await
    .map_err(|error| ReadChatError::Failed(error.to_string()))
}

/// The newest assistant message of `chat_id`, or `None` when it has none.
/// Follows agent-switch links like [`read_page`].
pub async fn last_reply(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
) -> Result<Option<String>, ReadChatError> {
    let first = match load(persistence, chat_id).await {
        Ok(first) => first,
        Err(SessionPersistenceError::SessionNotFound) => return Err(ReadChatError::NotFound),
        Err(error) => return Err(ReadChatError::Failed(error.to_string())),
    };
    // Newest segment first: a chat that switched agents keeps the earlier
    // agent's reply until the new one answers.
    let mut segments = vec![first];
    let mut visited: std::collections::HashSet<String> =
        [chat_id.to_string()].into_iter().collect();
    for _ in 1..MAX_LINKED_SEGMENTS {
        let Some((linked, _)) = segments
            .last()
            .and_then(|segment| switch_link(&segment.records))
            .filter(|(id, _)| !visited.contains(id))
        else {
            break;
        };
        visited.insert(linked.clone());
        match load(persistence, &linked).await {
            Ok(next) => segments.push(next),
            Err(error) => {
                log::warn!(
                    "[read-chat] last reply: linked chat {} unreadable: {error}",
                    redact_session_id(&linked)
                );
                break;
            }
        }
    }
    tokio::task::spawn_blocking(move || {
        segments
            .iter()
            .rev()
            .find_map(|segment| newest_reply(&segment.metadata, &segment.records))
    })
    .await
    .map_err(|error| ReadChatError::Failed(error.to_string()))
}

/// The newest assistant message of `chat_id`, read from the end of what it
/// saved only. `None` also when it cannot be read.
pub(crate) async fn newest_answer(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
) -> Option<String> {
    /// A turn may end with many messages of other kinds.
    const TAIL: usize = 20;
    // What is not saved yet is missing then, and that is all.
    let _ = persistence.flush_session(chat_id).await;
    let metadata = persistence.metadata(chat_id).ok()?;
    let records = persistence.replay_tail_async(chat_id.to_string(), TAIL);
    let records = records.await.ok()?;
    let newest = tokio::task::spawn_blocking(move || newest_reply(&metadata, &records));
    newest.await.ok().flatten()
}

/// The newest assistant message of the turn `turn_id` in `chat_id`, or `None`
/// when the turn left none: an earlier turn's reply is never answered.
pub async fn turn_reply(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
    turn_id: String,
) -> Result<Option<String>, ReadChatError> {
    let chat = match load(persistence, chat_id).await {
        Ok(chat) => chat,
        Err(SessionPersistenceError::SessionNotFound) => return Err(ReadChatError::NotFound),
        Err(error) => return Err(ReadChatError::Failed(error.to_string())),
    };
    tokio::task::spawn_blocking(move || {
        let turn = place_of_turn(&chat.records, &turn_id)?;
        newest_reply(&chat.metadata, &chat.records[turn])
    })
    .await
    .map_err(|error| ReadChatError::Failed(error.to_string()))
}

/// What `chat_id` saved of the work the turn `turn_id` began, so far, with the
/// seq of its prompt. Empty when the chat has no such turn. With that seq as
/// `known`, only the records from there on are read.
pub async fn turn_records(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
    turn_id: &str,
    known: Option<u64>,
) -> Result<(Vec<PersistedEventRecord>, Option<u64>), ReadChatError> {
    let continues = |record: &PersistedEventRecord| {
        turn_of_prompt(record).is_some_and(crate::crew::rooms::goes_on)
    };
    let before = known.map_or(0, |prompt| prompt.saturating_sub(1));
    // A log that was repaired may have the prompt elsewhere.
    let cursors = if before > 0 { vec![before, 0] } else { vec![0] };
    for cursor in cursors {
        let mut chat = match load_after(persistence, chat_id, cursor).await {
            Ok(chat) => chat,
            Err(SessionPersistenceError::SessionNotFound) => return Err(ReadChatError::NotFound),
            Err(error) => return Err(ReadChatError::Failed(error.to_string())),
        };
        if let Some(work) = place_of_prompt(&chat.records, turn_id, continues) {
            let prompt = chat.records[work.start - 1].seq;
            return Ok((chat.records.drain(work).collect(), Some(prompt)));
        }
    }
    Ok((Vec::new(), None))
}

/// Everything `chat_id` saved. An error also when the newest may be missing.
pub(crate) async fn saved_records(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
) -> Result<Vec<PersistedEventRecord>, ReadChatError> {
    match load_after(persistence, chat_id, 0).await {
        Ok(chat) if chat.stale => Err(ReadChatError::Failed("records may be missing".to_string())),
        Ok(chat) => Ok(chat.records),
        Err(SessionPersistenceError::SessionNotFound) => Err(ReadChatError::NotFound),
        Err(error) => Err(ReadChatError::Failed(error.to_string())),
    }
}

fn is_prompt(record: &PersistedEventRecord) -> bool {
    record.type_ == "user_prompt"
}

fn turn_of_prompt(record: &PersistedEventRecord) -> Option<&str> {
    record.payload.get("turnId").and_then(Value::as_str)
}

/// The records of the turn `turn_id`: those after its prompt, up to the next
/// prompt.
fn place_of_turn(
    records: &[PersistedEventRecord],
    turn_id: &str,
) -> Option<std::ops::Range<usize>> {
    place_of_prompt(records, turn_id, |_| false)
}

/// The records after the prompt of `turn_id`, up to the next prompt that does
/// not continue it.
fn place_of_prompt(
    records: &[PersistedEventRecord],
    turn_id: &str,
    continues: impl Fn(&PersistedEventRecord) -> bool,
) -> Option<std::ops::Range<usize>> {
    let prompt = records
        .iter()
        .rposition(|record| is_prompt(record) && turn_of_prompt(record) == Some(turn_id))?;
    let start = prompt + 1;
    let len = records[start..]
        .iter()
        .position(|record| is_prompt(record) && !continues(record));
    Some(start..len.map_or(records.len(), |len| start + len))
}

/// The last assistant message with text in `records`.
fn newest_reply(metadata: &SessionMetadata, records: &[PersistedEventRecord]) -> Option<String> {
    chat_from_records(metadata, records, Names::default())
        .messages
        .into_iter()
        .rev()
        .find(|message| message.role == Role::Assistant && !message.body.trim().is_empty())
        .map(|message| message.body)
}

/// One readable segment: the chat's metadata and every durable record, plus
/// whether the durable tail may lag the live session.
struct Loaded {
    metadata: SessionMetadata,
    records: Vec<PersistedEventRecord>,
    /// `true` when the writer could not flush its queue — replay then works
    /// but can end before the session's newest records.
    stale: bool,
}

/// The chat's metadata and every durable record, after the writer flushed
/// what it had queued. A failed data flush leaves the tail potentially stale
/// (`stale`); a failed index write does not — durable records are already
/// complete and must not block reading a finalized chat.
async fn load(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
) -> Result<Loaded, SessionPersistenceError> {
    load_after(persistence, chat_id, 0).await
}

/// [`load`] with only the records after the seq `cursor`.
async fn load_after(
    persistence: &Arc<SessionPersistence>,
    chat_id: &str,
    cursor: u64,
) -> Result<Loaded, SessionPersistenceError> {
    let stale = match persistence.flush_session(chat_id).await {
        Ok(()) => false,
        Err(
            error @ (SessionPersistenceError::PersistenceUnhealthy(_)
            | SessionPersistenceError::WriterStopped),
        ) => {
            log::warn!(
                "[read-chat] flush of chat {} failed, durable records may lag: {error}",
                redact_session_id(chat_id)
            );
            true
        }
        Err(error) => {
            log::warn!(
                "[read-chat] flush of chat {} failed, reading durable state: {error}",
                redact_session_id(chat_id)
            );
            false
        }
    };
    let metadata = persistence.metadata(chat_id)?;
    let records = persistence
        .replay_after_async(chat_id.to_string(), cursor)
        .await?;
    Ok(Loaded {
        metadata,
        records,
        stale,
    })
}

/// The project's name from `registry` and the agent's name from the agents
/// this host has launched, when either knows the id.
pub(crate) fn names(
    metadata: &SessionMetadata,
    registry: Option<&crate::web::project_registry::ProjectRegistry>,
) -> Names {
    let project = metadata
        .project_id
        .as_deref()
        .and_then(|id| registry?.get(id).map(|project| project.name));
    let agent = agent_name(metadata.stable_agent_namespace.as_deref());
    Names { project, agent }
}

/// The name of the agent that a saved `namespace` stands for, if this host has
/// launched it.
pub(crate) fn agent_name(namespace: Option<&str>) -> Option<String> {
    let id = namespace?.strip_prefix("config:")?;
    let service = crate::automation::service::installed()?;
    let config = service.engine().agents().resolve(id);
    config.map(|config| config.name)
}

#[cfg(test)]
#[path = "chat_reader_tests.rs"]
mod tests;
