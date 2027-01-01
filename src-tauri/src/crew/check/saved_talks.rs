//! The first start: what the person wrote in the chats of the crew and in its
//! groups before the host kept that is read once, in the background. Where
//! things went before cannot be won back, because no log has it.
//!
//! Only the chats of the crew, because only there a prompt is known to be a
//! person's. A computer that has thousands of them must not feel it, so it
//! begins late, takes the newest first, rests between two and stops at a limit.
//! Until it is over the host does not say that it did not see an address. One
//! that stops in between begins again: what is learned twice is learned once.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_client_protocol::schema::v1::ContentBlock;
use serde_json::Value;
use tokio::runtime::Handle;

use super::known::{on_phone, KEEP_MS};
use crate::acp::session_persistence::SessionPersistence;
use crate::acp::AcpManager;
use crate::crew::follow_up::request_of;
use crate::crew::rooms::text::without_names_line;
use crate::crew::rooms::{self, RoomsEngine};
use crate::crew::skills::{own_words, typed};
use crate::crew::store::now_ms;
use crate::crew::CrewStore;

/// The start of the host has enough to do.
const BEGINS_AFTER: Duration = Duration::from_secs(20);
const RESTS_FOR: Duration = Duration::from_millis(50);
const MAX_CHATS: usize = 200;
/// Bytes read at the end of one log, and of all logs.
const MAX_OF_CHAT: u64 = 8 * 1024 * 1024;
const MAX_OF_ALL: u64 = 256 * 1024 * 1024;
const MAX_GROUP_MESSAGES: usize = 5_000;
/// Turns that other programs send. Theirs are the words of an AI.
const OF_AN_AI: [&str; 2] = ["worker-chat-", "mcp-"];

/// Reads the saved talks of the crew on `handle`, when no start did so yet.
pub fn read_saved_talks(acp: &Arc<AcpManager>, store: &Arc<CrewStore>, handle: &Handle) {
    if store.known.are_talks_read() {
        return;
    }
    let (acp, store) = (Arc::clone(acp), Arc::clone(store));
    handle.spawn(async move {
        tokio::time::sleep(BEGINS_AFTER).await;
        if let Some(saved) = acp.persistence() {
            read(&store, &saved, rooms::installed()).await;
        }
    });
}

async fn read(
    store: &Arc<CrewStore>,
    saved: &Arc<SessionPersistence>,
    rooms: Option<Arc<RoomsEngine>>,
) {
    let began = Instant::now();
    let (mut chats, mut bytes) = (0, 0);
    for chat in newest_chats(store, saved) {
        if bytes >= MAX_OF_ALL {
            break;
        }
        let (store, saved) = (Arc::clone(store), Arc::clone(saved));
        let read = tokio::task::spawn_blocking(move || read_chat(&store, &saved, &chat));
        bytes += read.await.unwrap_or_default();
        chats += 1;
        tokio::time::sleep(RESTS_FOR).await;
    }
    let its = Arc::clone(store);
    let messages = tokio::task::spawn_blocking(move || read_groups(&its, rooms.as_deref()));
    let messages = messages.await.unwrap_or_default();
    store.known.talks_are_read();
    log::info!(
        "[crew] read {chats} saved talks and {messages} group messages for known addresses: {bytes} bytes in {} ms",
        began.elapsed().as_millis()
    );
}

/// The chats of the crew that are worth it, the newest first.
fn newest_chats(store: &CrewStore, saved: &SessionPersistence) -> Vec<String> {
    let crew = store.state();
    let personal = crew.members.into_iter().filter_map(|member| member.chat_id);
    let placed = crew.place_chats.into_iter().filter(|chat| !chat.gone);
    let kept = crew.retained_chats.into_iter().filter(|chat| !chat.gone);
    let since = now_ms().saturating_sub(KEEP_MS);
    let chats = personal
        .chain(placed.map(|chat| chat.chat_id))
        .chain(kept.map(|chat| chat.chat_id));
    let mut chats: Vec<(u64, String)> = chats
        .filter_map(|chat| Some((saved.metadata(&chat).ok()?.last_activity_at, chat)))
        .filter(|(at, _)| *at >= since)
        .collect();
    chats.sort_unstable();
    let newest = chats.into_iter().rev().take(MAX_CHATS);
    newest.map(|(_, chat)| chat).collect()
}

/// Answers how many bytes it read.
fn read_chat(store: &CrewStore, saved: &SessionPersistence, chat: &str) -> u64 {
    let Ok((prompts, bytes)) = saved.sent_prompts(chat, MAX_OF_CHAT) else {
        log::warn!("[crew] a saved talk could not be read for known addresses");
        return 0;
    };
    let Some(place) = store.place_of(chat) else {
        return bytes;
    };
    for prompt in prompts {
        if is_of_person(&prompt.payload) {
            let all = typed(&blocks(&prompt.payload["content"]));
            let is_from_phone = !prompt.payload["via"].is_null();
            if is_from_phone && !on_phone::MAKES_KNOWN {
                continue;
            }
            let words = if is_from_phone {
                without_names_line(&all)
            } else {
                all.as_str()
            };
            store
                .known
                .wrote_before(place.group(), words, prompt.recorded_at);
        }
    }
    bytes
}

/// Whether a person sent the prompt, and not the host or another AI. An edited
/// draft has the member's words too, and which ones is not known any more.
pub(in crate::crew) fn is_of_person(prompt: &Value) -> bool {
    let turn = prompt["turnId"].as_str().unwrap_or_default();
    prompt["origin"].is_null()
        && !rooms::goes_on(turn)
        && request_of(turn).is_none()
        && !OF_AN_AI.iter().any(|start| turn.starts_with(start))
}

/// Those that can be read. A picture is saved without its bytes.
fn blocks(content: &Value) -> Vec<ContentBlock> {
    let blocks = content.as_array().into_iter().flatten();
    blocks
        .filter_map(|block| serde_json::from_value(block.clone()).ok())
        .collect()
}

/// Answers how many messages it read.
fn read_groups(store: &CrewStore, rooms: Option<&RoomsEngine>) -> usize {
    let texts = |rooms: &RoomsEngine| {
        let store = rooms.store();
        store.typed_texts(MAX_GROUP_MESSAGES, on_phone::MAKES_KNOWN)
    };
    let texts = rooms.map(texts);
    let Some(Ok(texts)) = texts else {
        return 0;
    };
    for (group, text, at) in &texts {
        let at = u64::try_from(*at).unwrap_or_default();
        store.known.wrote_before(Some(group), &own_words(text), at);
    }
    texts.len()
}

#[cfg(test)]
#[path = "saved_talks_tests.rs"]
mod tests;
