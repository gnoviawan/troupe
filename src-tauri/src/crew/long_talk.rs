//! Whether a talk is long, so a client can offer a new topic: half of what the
//! AI can hold is in use, or the AI cut the talk down once. Where the AI tells
//! neither, what the person wrote is counted. An answer to it is never waited
//! for, and nothing happens by itself.
//!
//! The chat's saved log has all of that, so nothing else is kept on disk: what
//! was heard is in memory, and a host that starts reads it from the log.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use serde_json::Value;

use super::check::is_of_person;
use super::model::CrewState;
use super::store::CrewStore;
use super::told::is_compaction;
use crate::acp::session_persistence::{SessionPersistence, SENT};
use crate::automation::initiative::is_begun_alone;
use crate::web::sink::AcpEvent;

/// So many messages of people make a talk long when no AI in it says how much it
/// has in use.
pub(crate) const MESSAGES: usize = 60;
/// Bytes read at the end of one log.
const MOST: u64 = 64 * 1024 * 1024;
const USES: &str = "usage_update";
const TELLS_OF_ITSELF: &str = "session_info_update";
const USES_A_TOOL: &str = "tool_call";

/// How long the talks in the members' chats are, by the chat.
#[derive(Default)]
pub(crate) struct LongTalks {
    chats: Mutex<HashMap<String, Size>>,
    /// The logs were read since the host started. Before that nobody knows which
    /// AI says how much it has in use.
    were_read: AtomicBool,
}

/// What is known of one chat.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Size {
    /// The AI says how much it has in use.
    pub(crate) is_told: bool,
    /// Half of what it can hold was in use, or it cut the talk down.
    is_much: bool,
    /// What the person wrote here themselves.
    written: usize,
}

impl Size {
    pub(crate) const fn is_long(&self) -> bool {
        self.is_much || (!self.is_told && self.written >= MESSAGES)
    }

    /// `type_` is that of the record, which the event has too.
    fn hears(&mut self, type_: &str, payload: &Value) {
        match type_ {
            USES => {
                let size = payload["size"].as_u64().filter(|size| *size > 0);
                if let (Some(used), Some(size)) = (payload["used"].as_u64(), size) {
                    self.is_told = true;
                    self.is_much |= used.saturating_mul(2) >= size;
                }
            }
            TELLS_OF_ITSELF => self.is_much |= payload["compaction"]["status"] == "completed",
            USES_A_TOOL => self.is_much |= is_compaction(&payload["toolCall"]),
            _ if SENT.contains(&type_) && is_the_persons(payload) => self.written += 1,
            _ => {}
        }
    }
}

fn is_the_persons(prompt: &Value) -> bool {
    let turn = prompt["turnId"].as_str().unwrap_or_default();
    is_of_person(prompt) && !is_begun_alone(turn)
}

impl LongTalks {
    pub(crate) fn size(&self, chat: &str) -> Size {
        self.chats.lock().get(chat).copied().unwrap_or_default()
    }

    /// Whether an AI that said nothing of what it has in use does not say it.
    pub(crate) fn were_read(&self) -> bool {
        self.were_read.load(Ordering::Acquire)
    }

    pub(crate) fn note_read(&self) {
        self.were_read.store(true, Ordering::Release);
    }

    /// Hears `event` of `chat`. Answers whether another talk may be long since
    /// then, or one not any more. Asks `is_members` only about an event that can
    /// say so.
    pub(crate) fn hears(
        &self,
        chat: &str,
        event: &AcpEvent,
        is_members: impl FnOnce() -> bool,
    ) -> bool {
        let type_ = event.type_.strip_prefix("acp:").unwrap_or(event.type_);
        // Every word of every chat passes here.
        if ![USES, TELLS_OF_ITSELF, USES_A_TOOL].contains(&type_) {
            return false;
        }
        let mut now = self.size(chat);
        let before = now;
        now.hears(type_, &event.payload);
        if now == before || !is_members() {
            return false;
        }
        self.learns(chat, now)
    }

    /// Reads the log of `chat`, with the answer of [`Self::hears`]. It reads the
    /// disk.
    pub(crate) fn read(&self, saved: &SessionPersistence, chat: &str) -> bool {
        let types = [USES, TELLS_OF_ITSELF, SENT[0], SENT[1]];
        // Nobody wrote there yet, or the log is gone.
        let Ok((records, _)) = saved.records_of(chat, MOST, &types) else {
            return false;
        };
        let mut read = Size::default();
        for record in &records {
            read.hears(&record.type_, &record.payload);
        }
        self.learns(chat, read)
    }

    /// An AI that says how much it has in use ends the counting, in its own chat
    /// and in its group.
    fn learns(&self, chat: &str, heard: Size) -> bool {
        let mut chats = self.chats.lock();
        let known = chats.entry(chat.to_string()).or_default();
        let before = (known.is_told, known.is_long());
        known.is_told |= heard.is_told;
        known.is_much |= heard.is_much;
        known.written = known.written.max(heard.written);
        before != (known.is_told, known.is_long())
    }

    /// The members' own chats of `crew` that are long.
    pub(super) fn own_chats(&self, crew: &CrewState) -> BTreeSet<String> {
        let chats = self.chats.lock();
        let is_long = |chat: &&String| chats.get(*chat).is_some_and(Size::is_long);
        let own = crew
            .members
            .iter()
            .filter_map(|member| member.chat_id.as_ref());
        own.filter(is_long).cloned().collect()
    }
}

impl CrewStore {
    pub(crate) fn long_talks(&self) -> &LongTalks {
        &self.long
    }

    /// Send the view when another talk in it is long. Blocking.
    pub(crate) fn announce_long(&self) {
        let _writer = self.writer.lock();
        if self.long.own_chats(&self.state()) != self.view().long {
            log::info!("[crew] which talks with a member are long changed");
            self.announce();
        }
    }
}

#[cfg(test)]
#[path = "long_talk_tests.rs"]
mod tests;
