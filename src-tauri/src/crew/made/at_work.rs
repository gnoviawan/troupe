//! Which member works in which chat now, and what is heard of it: its last words
//! and the files its tools name. Work that is over is known until somebody has
//! looked at what it made.

use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use troupe_crew_words::first_words::opening;
use troupe_protocol::ws::CrewNoteFrom;

use super::look::CLOCK_STEP_MS;
use crate::acp::events;
use crate::crew::remembered::{Hire, SILENT_FOR};
use crate::crew::rooms::store::cut;
use crate::crew::store::now_ms;
use crate::web::sink::AcpEvent;

const MAX_ANSWER_BYTES: usize = 256 * 1024;
const MAX_TOOL_FILES: usize = 500;
/// So much work that is over is known, the newest.
const MAX_OVER: usize = 100;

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
    /// See [`super::Turn::follows_others`].
    #[serde(default)]
    pub follows_others: bool,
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
    pub follows_others: bool,
}

struct Work {
    number: u64,
    hire: Hire,
    chat: String,
    from: CrewNoteFrom,
    since: u64,
    began: Instant,
    is_alone: bool,
    follows_others: bool,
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
            follows_others: self.follows_others,
        }
    }
}

/// Work that is over, and whose files somebody looks for or has looked for.
struct Over {
    from: CrewNoteFrom,
    /// How its answer begins, for a push. It is never written anywhere.
    opening: String,
    is_looked_at: bool,
}

#[derive(Default)]
struct Running {
    all: Vec<Work>,
    count: u64,
    /// The oldest first.
    over: VecDeque<Over>,
}

impl Running {
    /// Ends the work `at`, whose files are looked for from now on.
    fn end(&mut self, at: usize) -> Ended {
        let ended = self.all.swap_remove(at).end();
        self.over.push_back(Over {
            from: ended.from.clone(),
            opening: opening_of(&ended.answer),
            is_looked_at: false,
        });
        if self.over.len() > MAX_OVER {
            self.over.pop_front();
        }
        ended
    }
}

fn opening_of(answer: &str) -> String {
    opening(answer.trim()).to_string()
}

/// Whether work from `from` is one of the turns `turns` of `chat`, or goes on
/// with one.
pub(super) fn is_of(from: &CrewNoteFrom, chat: &str, turns: &[String]) -> bool {
    let mut names = from.turn_id.iter().chain(&from.goes_on_with);
    from.chat_id.as_deref() == Some(chat) && names.any(|turn| turns.contains(turn))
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
        let before = before.map(|at| running.end(at));
        let since = now_ms();
        let has_just_ended = |over: &Over| {
            let is_other = over.from.chat_id.as_deref() != Some(chat);
            is_other && over.from.at.saturating_add(CLOCK_STEP_MS) >= since
        };
        let follows_others = running.all.iter().any(|work| work.chat != chat)
            || running.over.iter().any(has_just_ended);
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
            since,
            began: Instant::now(),
            is_alone,
            follows_others,
            heard: (!is_turn).then(Instant::now),
            answer: String::new(),
            is_whole: false,
            tools: BTreeSet::new(),
        });
        Some((number, before))
    }

    /// The turn `number` is over. Say with [`Self::looked_at`] when somebody has
    /// looked at what it made.
    pub fn end(&self, number: u64) -> Option<Ended> {
        let mut running = self.0.lock();
        let at = running.all.iter().position(|work| work.number == number)?;
        Some(running.end(at))
    }

    /// The agent never got the turn `number`, unless that is over already.
    pub fn never_began(&self, number: u64) {
        self.0.lock().all.retain(|work| work.number != number);
    }

    /// Nobody looks any more for what the work from `from` made.
    pub fn looked_at(&self, from: &CrewNoteFrom) {
        let mut running = self.0.lock();
        let mut open = running.over.iter_mut().filter(|over| !over.is_looked_at);
        if let Some(over) = open.find(|over| over.from == *from) {
            over.is_looked_at = true;
        }
    }

    /// Whether it is still to be found out what the turns `turns` of `chat`
    /// made: one of them runs, or somebody looks for its files.
    pub fn are_open(&self, chat: &str, turns: &[String]) -> bool {
        let running = self.0.lock();
        let mut works = running.all.iter().filter(|work| work.heard.is_none());
        let mut over = running.over.iter().filter(|over| !over.is_looked_at);
        works.any(|work| is_of(&work.from, chat, turns))
            || over.any(|over| is_of(&over.from, chat, turns))
    }

    /// How the answer of the turn `turn` of `chat` begins, which ended lately or
    /// ends now, with what went on with it since: the newest words. Empty when it
    /// has none, `None` when nobody knows any more.
    pub fn opening(&self, chat: &str, turn: &str) -> Option<String> {
        let running = self.0.lock();
        let is_it = |work: &&Work| {
            let from = &work.from;
            from.chat_id.as_deref() == Some(chat) && from.turn_id.as_deref() == Some(turn)
        };
        let ends_now = running.all.iter().filter(is_it);
        let ends_now = ends_now.map(|work| opening_of(&work.answer));
        let turns = [turn.to_string()];
        let over = running.over.iter().rev();
        let over = over.filter(|over| is_of(&over.from, chat, &turns));
        let mut all = ends_now.chain(over.map(|over| over.opening.clone()));
        let newest = all.next()?;
        if newest.is_empty() {
            all.find(|before| !before.is_empty()).or(Some(newest))
        } else {
            Some(newest)
        }
    }

    /// The agent of `chat` no longer goes on without a turn.
    pub fn end_without_turn(&self, chat: &str) -> Option<Ended> {
        let mut running = self.0.lock();
        let is_it = |work: &Work| work.chat == chat && work.heard.is_some();
        let at = running.all.iter().position(is_it)?;
        if running.all[at].is_silent() {
            running.all.swap_remove(at);
            return None;
        }
        Some(running.end(at))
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
            follows_others: work.follows_others,
        });
        saved.collect()
    }
}

#[cfg(test)]
#[path = "at_work_tests.rs"]
mod tests;
