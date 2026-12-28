//! Prompts the host is still getting ready, which the agent has not seen. A
//! crew member's chat is put in its mode first, and that waits for the agent
//! (see [`crate::crew::asking`]).
//!
//! In that time the driver knows no turn, so a Stop has to end the prompt
//! here. And a client that lost its connection asks for the same turn again:
//! it has to hear how the first try ended, also when that was a while ago. A
//! turn that someone stopped is never sent.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use super::prompt_turn::PromptTurnError;
use crate::acp::AgentId;

/// How far a try is.
enum Progress {
    Preparing,
    /// The driver has the prompt or is getting it.
    HandedOver,
    Refused(PromptTurnError),
}

struct Entry {
    id: u64,
    agent: AgentId,
    chat: String,
    turn: Option<String>,
    stop: CancellationToken,
    progress: watch::Receiver<Progress>,
}

/// How many stopped turns are remembered. A client asks again within moments.
const STOPPED_LIMIT: usize = 64;

#[derive(Default)]
pub struct StartingTurns {
    entries: Mutex<Vec<Entry>>,
    /// The chat and id of the last turns that were stopped.
    stopped: Mutex<VecDeque<(String, String)>>,
    next: AtomicU64,
}

impl StartingTurns {
    /// `turn` of `chat` is being made ready for `agent` until the answer is
    /// dropped.
    pub(crate) fn begin(
        self: &Arc<Self>,
        agent: &AgentId,
        chat: &str,
        turn: Option<&str>,
    ) -> StartingTurn {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let stop = CancellationToken::new();
        let (progress, receiver) = watch::channel(Progress::Preparing);
        self.entries.lock().push(Entry {
            id,
            agent: agent.clone(),
            chat: chat.to_string(),
            turn: turn.map(str::to_string),
            stop: stop.clone(),
            progress: receiver,
        });
        StartingTurn {
            turns: Arc::clone(self),
            id,
            stop,
            progress,
        }
    }

    /// Stop what is being made ready for `chat`: `turn` only, or everything.
    /// Answers whether there was any.
    pub fn stop(&self, chat: &str, turn: Option<&str>) -> bool {
        let entries = self.entries.lock();
        let mut found = false;
        for entry in entries.iter().filter(|entry| entry.chat == chat) {
            if turn.is_none() || entry.turn.as_deref() == turn {
                entry.stop.cancel();
                found = true;
            }
        }
        found
    }

    /// Whether a turn of `chat` is being made ready for `agent`. It counts until
    /// the driver has it, so another agent cannot take the chat in between.
    pub(crate) fn any_on(&self, agent: &AgentId, chat: &str) -> bool {
        let entries = self.entries.lock();
        entries
            .iter()
            .any(|entry| entry.chat == chat && entry.agent == *agent)
    }

    /// How many turns are being made ready for `agent`, in any chat.
    pub(crate) fn on(&self, agent: &AgentId) -> usize {
        let entries = self.entries.lock();
        entries.iter().filter(|entry| entry.agent == *agent).count()
    }

    /// Whether `turn` was stopped before the agent got it.
    pub(super) fn was_stopped(&self, chat: &str, turn: &str) -> bool {
        let stopped = self.stopped.lock();
        stopped.iter().any(|(c, t)| c == chat && t == turn)
    }

    fn note_stopped(&self, id: u64) {
        let entries = self.entries.lock();
        let entry = entries.iter().find(|entry| entry.id == id);
        let Some((chat, turn)) = entry.and_then(|e| Some((e.chat.clone(), e.turn.clone()?))) else {
            return;
        };
        let mut stopped = self.stopped.lock();
        if stopped.len() == STOPPED_LIMIT {
            stopped.pop_front();
        }
        stopped.push_back((chat, turn));
    }

    /// The try of `turn` that is under way.
    pub(super) fn find(&self, chat: &str, turn: &str) -> Option<FirstTry> {
        let entries = self.entries.lock();
        let mut tries = entries.iter().filter(|entry| entry.chat == chat);
        let entry = tries.find(|entry| entry.turn.as_deref() == Some(turn))?;
        Some(FirstTry(entry.progress.clone()))
    }
}

/// A try of a turn, seen by a second request for it.
pub(super) struct FirstTry(watch::Receiver<Progress>);

impl FirstTry {
    /// Why the try was refused; `None` once the driver is given the prompt.
    pub(super) async fn refusal(mut self) -> Option<PromptTurnError> {
        let is_over = |progress: &Progress| !matches!(progress, Progress::Preparing);
        let progress = self.0.wait_for(is_over).await.ok()?;
        match &*progress {
            Progress::Refused(error) => Some(error.clone()),
            Progress::Preparing | Progress::HandedOver => None,
        }
    }
}

pub(crate) struct StartingTurn {
    turns: Arc<StartingTurns>,
    id: u64,
    stop: CancellationToken,
    progress: watch::Sender<Progress>,
}

impl StartingTurn {
    pub(super) async fn stopped(&self) {
        self.stop.cancelled().await;
    }

    pub(super) fn is_stopped(&self) -> bool {
        self.stop.is_cancelled()
    }

    /// The agent never gets the prompt, also not when a client asks for the
    /// turn again. Call it with the turn still claimed.
    pub(super) fn end_stopped(&self) -> PromptTurnError {
        self.turns.note_stopped(self.id);
        PromptTurnError::Stopped
    }

    /// The driver gets the prompt now. A Stop still counts.
    pub(super) fn hand_over(&self) {
        self.progress.send_replace(Progress::HandedOver);
    }

    /// End the try as refused. Answers whether another request heard it.
    pub(super) fn refuse(self, error: &PromptTurnError) -> bool {
        self.progress.send_replace(Progress::Refused(error.clone()));
        // One receiver is the entry's own.
        self.progress.receiver_count() > 1
    }
}

impl Drop for StartingTurn {
    fn drop(&mut self) {
        self.turns
            .entries
            .lock()
            .retain(|entry| entry.id != self.id);
    }
}

#[cfg(test)]
#[path = "starting_turns_tests.rs"]
mod tests;
