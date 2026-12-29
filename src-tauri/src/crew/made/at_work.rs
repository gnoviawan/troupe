//! Which member works in which chat now, and what is heard of it: its last words
//! and the files its tools name.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use troupe_protocol::ws::CrewNoteFrom;

use crate::acp::events;
use crate::crew::remembered::{Hire, SILENT_FOR};
use crate::crew::rooms::store::cut;
use crate::crew::store::now_ms;
use crate::web::sink::AcpEvent;

const MAX_ANSWER_BYTES: usize = 256 * 1024;
const MAX_TOOL_FILES: usize = 500;

/// A turn that runs, as the file has it for a host that finds it cut off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AtWork {
    pub member_id: String,
    pub hire: u64,
    pub from: CrewNoteFrom,
    /// When it began (epoch ms).
    pub since: u64,
    /// The member worked in no other chat meanwhile.
    pub is_alone: bool,
}

/// Work of a member that is over.
pub(super) struct Ended {
    pub hire: Hire,
    pub from: CrewNoteFrom,
    /// When it began and ended (epoch ms), by a clock that stood still for it.
    pub since: u64,
    pub now: u64,
    pub answer: String,
    pub tools: Vec<PathBuf>,
    pub is_alone: bool,
}

struct Work {
    number: u64,
    hire: Hire,
    chat: String,
    from: CrewNoteFrom,
    since: u64,
    began: Instant,
    is_alone: bool,
    /// The agent goes on without a turn: when its chat was last heard from.
    heard: Option<Instant>,
    /// What was said since the last tool call or thought.
    answer: String,
    /// The next words do not go on with `answer`.
    is_whole: bool,
    tools: BTreeSet<PathBuf>,
}

impl Work {
    /// Its end was told before its begin, or nobody told it.
    fn is_silent(&self) -> bool {
        self.heard.is_some_and(|heard| heard.elapsed() > SILENT_FOR)
    }

    fn say(&mut self, text: &str) {
        if self.is_whole {
            if text.trim().is_empty() {
                return;
            }
            self.answer.clear();
            self.is_whole = false;
        }
        let room = MAX_ANSWER_BYTES - self.answer.len();
        self.answer.push_str(cut(text, room));
    }

    fn uses(&mut self, tool: &Value) {
        let files = tool["locations"].as_array().into_iter().flatten();
        for file in files.filter_map(|file| file["path"].as_str()) {
            if self.tools.len() < MAX_TOOL_FILES {
                self.tools.insert(PathBuf::from(file));
            }
        }
    }

    fn end(self) -> Ended {
        let took = u64::try_from(self.began.elapsed().as_millis()).unwrap_or(u64::MAX);
        let now = now_ms();
        Ended {
            hire: self.hire,
            from: CrewNoteFrom {
                at: now,
                ..self.from
            },
            // The clock may have been set back meanwhile.
            since: self.since.min(now.saturating_sub(took)),
            now,
            answer: self.answer,
            tools: self.tools.into_iter().collect(),
            is_alone: self.is_alone,
        }
    }
}

#[derive(Default)]
struct Running {
    all: Vec<Work>,
    count: u64,
}

/// Its lock is held for a moment only: every word an agent says takes it.
#[derive(Default)]
pub(super) struct Works(Mutex<Running>);

impl Works {
    /// Work begins in `chat`, with its number. With `is_turn` it is a turn, and
    /// ends what the agent did there without one, which is answered too. `None`
    /// when the agent goes on without a turn in a chat that is known to work.
    pub fn begin(
        &self,
        hire: &Hire,
        chat: &str,
        from: CrewNoteFrom,
        is_turn: bool,
    ) -> Option<(u64, Option<Ended>)> {
        let mut running = self.0.lock();
        running.all.retain(|work| !work.is_silent());
        let at = running.all.iter().position(|work| work.chat == chat);
        if !is_turn && at.is_some() {
            return None;
        }
        let is_replaced = |at: &usize| running.all[*at].heard.is_some();
        let before = at.filter(is_replaced);
        let before = before.map(|at| running.all.swap_remove(at).end());
        let mut is_alone = true;
        let others = running.all.iter_mut();
        for other in others.filter(|other| other.hire == *hire && other.chat != chat) {
            (is_alone, other.is_alone) = (false, false);
        }
        running.count += 1;
        let number = running.count;
        running.all.push(Work {
            number,
            hire: hire.clone(),
            chat: chat.to_string(),
            from,
            since: now_ms(),
            began: Instant::now(),
            is_alone,
            heard: (!is_turn).then(Instant::now),
            answer: String::new(),
            is_whole: false,
            tools: BTreeSet::new(),
        });
        Some((number, before))
    }

    /// The turn `number` is over.
    pub fn end(&self, number: u64) -> Option<Ended> {
        let mut running = self.0.lock();
        let at = running.all.iter().position(|work| work.number == number)?;
        Some(running.all.swap_remove(at).end())
    }

    /// The agent of `chat` no longer goes on without a turn.
    pub fn end_without_turn(&self, chat: &str) -> Option<Ended> {
        let mut running = self.0.lock();
        let is_it = |work: &Work| work.chat == chat && work.heard.is_some();
        let at = running.all.iter().position(is_it)?;
        let work = running.all.swap_remove(at);
        (!work.is_silent()).then(|| work.end())
    }

    /// Something happens in `chat`.
    pub fn hear(&self, chat: &str, event: &AcpEvent) {
        let mut running = self.0.lock();
        // The newest: the turn before it may only wait to be looked at.
        let work = running.all.iter_mut().rev().find(|work| work.chat == chat);
        let Some(work) = work else {
            return;
        };
        if let Some(heard) = &mut work.heard {
            *heard = Instant::now();
        }
        let payload = &event.payload;
        match event.type_ {
            // A sub-agent says it to the agent, not to the user.
            events::EVENT_MESSAGE_CHUNK if payload.get("parentToolCallId").is_some() => {}
            events::EVENT_MESSAGE_CHUNK if payload["role"] == "agent" => {
                work.say(payload["content"]["text"].as_str().unwrap_or_default());
            }
            events::EVENT_MESSAGE_CHUNK => work.is_whole |= payload["role"] == "thought",
            events::EVENT_TOOL_CALL => {
                work.is_whole = true;
                work.uses(&payload["toolCall"]);
            }
            events::EVENT_TOOL_CALL_UPDATE => work.uses(&payload["update"]),
            _ => {}
        }
    }

    /// The turns that run and can be found again.
    pub fn saved(&self) -> Vec<AtWork> {
        let running = self.0.lock();
        let turns = running.all.iter().filter(|work| work.heard.is_none());
        let named = turns.filter(|work| work.from.turn_id.is_some());
        let saved = named.map(|work| AtWork {
            member_id: work.hire.0.clone(),
            hire: work.hire.1,
            from: work.from.clone(),
            since: work.since,
            is_alone: work.is_alone,
        });
        saved.collect()
    }
}

#[cfg(test)]
#[path = "at_work_tests.rs"]
mod tests;
