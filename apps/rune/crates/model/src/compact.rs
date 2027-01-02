//! The Compact button's request (`compact-request.ts`): pending from the press until the
//! agent's turn ran and ended, failed when the agent reported a failed compaction or nothing
//! settled within [`COMPACT_TIMEOUT_S`]. It never sticks: a disconnect resets it at once.

use crate::acp::types::Compaction;

/// How long a Compact press may stay pending before the button gives up (`COMPACT_TIMEOUT_MS`).
pub const COMPACT_TIMEOUT_S: f64 = 60.0;

/// `CompactPhase`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompactPhase {
    #[default]
    Idle,
    Pending,
    Failed,
}

/// `CompactState`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CompactState {
    pub phase: CompactPhase,
    /// The agent showed it picked the request up (a turn or a compaction marker).
    pub saw_activity: bool,
    /// `usage.updatedAt` at the failure; the error clears on the next report.
    pub failed_at_usage: Option<f64>,
}

/// `CompactSignals`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CompactSignals {
    /// False when the session is not active (closed, error, reconnecting).
    pub connected: bool,
    pub active_turn: bool,
    pub compaction: Option<Compaction>,
    pub usage_updated_at: Option<f64>,
}

/// `CompactEvent`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompactEvent {
    Request,
    Timeout(Option<f64>),
    Signals(CompactSignals),
}

/// `compactReducer`.
#[must_use]
pub fn reduce(state: CompactState, event: CompactEvent) -> CompactState {
    match event {
        CompactEvent::Request => {
            if state.phase == CompactPhase::Pending {
                return state;
            }
            CompactState { phase: CompactPhase::Pending, saw_activity: false, failed_at_usage: None }
        }
        CompactEvent::Timeout(usage_updated_at) => {
            if state.phase != CompactPhase::Pending {
                return state;
            }
            CompactState { phase: CompactPhase::Failed, saw_activity: false, failed_at_usage: usage_updated_at }
        }
        CompactEvent::Signals(CompactSignals { connected, active_turn, compaction, usage_updated_at }) => {
            if state.phase == CompactPhase::Failed {
                // A disconnect or a fresh usage report clears the error line.
                if !connected || usage_updated_at != state.failed_at_usage {
                    return CompactState::default();
                }
                return state;
            }
            if state.phase != CompactPhase::Pending {
                return state;
            }
            if !connected {
                return CompactState::default();
            }
            if compaction == Some(Compaction::Failed) {
                return CompactState { phase: CompactPhase::Failed, saw_activity: false, failed_at_usage: usage_updated_at };
            }
            let busy = active_turn || compaction == Some(Compaction::Started);
            if busy {
                return CompactState { saw_activity: true, ..state };
            }
            // The turn ran and ended without a failure marker: compaction is done.
            if state.saw_activity {
                return CompactState::default();
            }
            state
        }
    }
}

/// `useCompactRequest`'s state with its clock. [`Self::tick`] runs each frame but hands the
/// reducer only signals that changed since the last ones it saw (React's effect runs on a
/// change of its dependencies), so a compaction marker already showing at the press is not
/// read as this request's outcome.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CompactRequest {
    pub state: CompactState,
    /// When the pending clock started; it waits while the agent reports compaction running.
    clock: Option<f64>,
    usage_updated_at: Option<f64>,
    /// The signals the reducer saw last.
    seen: Option<CompactSignals>,
    /// [`Outcome::count`] at the press.
    outcomes: u64,
}

/// The last compaction that ended in a chat. `count` grows with each one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub count: u64,
    pub failed: bool,
}

impl CompactRequest {
    /// Note the outcomes before the press.
    pub fn after(&mut self, last: Option<Outcome>) {
        self.outcomes = last.map_or(0, |last| last.count);
    }

    /// [`Self::tick`], reading an outcome that came after the press even when the turn
    /// ended in the same frame.
    pub fn tick_with(&mut self, now: f64, mut signals: CompactSignals, last: Option<Outcome>) -> Option<f64> {
        if let Some(last) = last.filter(|last| last.count > self.outcomes && self.state.phase == CompactPhase::Pending) {
            self.outcomes = last.count;
            self.state.saw_activity = true;
            self.seen = None;
            if last.failed {
                signals.compaction = Some(Compaction::Failed);
            }
        }
        self.tick(now, signals)
    }
}

impl CompactRequest {
    #[must_use]
    pub fn phase(&self) -> CompactPhase {
        self.state.phase
    }

    /// The press, with the chat's signals at that moment: false when a request is already
    /// pending (the caller sends nothing). The signals are the baseline the next ticks compare
    /// with, so only what changes after the press settles the request.
    pub fn request(&mut self, now: f64, signals: CompactSignals) -> bool {
        if self.state.phase == CompactPhase::Pending {
            return false;
        }
        self.seen = Some(signals);
        self.state = reduce(self.state, CompactEvent::Request);
        self.clock = Some(now);
        true
    }

    /// Feeds the signals and runs the clock. Returns when to look again.
    pub fn tick(&mut self, now: f64, signals: CompactSignals) -> Option<f64> {
        self.usage_updated_at = signals.usage_updated_at;
        if self.seen != Some(signals) {
            self.seen = Some(signals);
            self.state = reduce(self.state, CompactEvent::Signals(signals));
        }
        let compacting = signals.compaction == Some(Compaction::Started);
        if self.state.phase != CompactPhase::Pending || compacting {
            self.clock = None;
            return None;
        }
        let since = *self.clock.get_or_insert(now);
        if now - since >= COMPACT_TIMEOUT_S {
            self.state = reduce(self.state, CompactEvent::Timeout(self.usage_updated_at));
            self.clock = None;
            return None;
        }
        Some(since + COMPACT_TIMEOUT_S)
    }
}

#[cfg(test)]
#[path = "compact_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "compact_props_tests.rs"]
mod props_tests;
