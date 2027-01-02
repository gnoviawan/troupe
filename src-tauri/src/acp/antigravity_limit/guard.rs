//! Keeps the supervisor from acting twice on one limit and from continuing a
//! chat in a loop.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use super::ModelGroup;

/// How long the same limit of one chat counts as a repeat.
pub(super) const REPEAT_WINDOW: Duration = Duration::from_secs(60);

/// The shortest wait before the host continues a chat by itself.
pub(super) const MIN_AUTO_WAIT: Duration = Duration::from_secs(60);

/// Automatic continuations of one chat in a row, with no successful turn and
/// no turn of the user between them.
pub(super) const MAX_AUTO_CONTINUATIONS: u32 = 3;

/// One limit of one chat.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Attempt {
    pub(super) session_id: String,
    pub(super) resets_at: Option<i64>,
    pub(super) account_id: String,
    pub(super) group: Option<ModelGroup>,
}

#[derive(Default)]
struct Streak {
    count: u32,
    /// The next turn of the chat is the host's continuation.
    expected: bool,
}

#[derive(Default)]
pub(super) struct Guard {
    seen: HashMap<Attempt, SystemTime>,
    streaks: HashMap<String, Streak>,
}

impl Guard {
    /// Record `attempt`. `false` when the same one came within
    /// [`REPEAT_WINDOW`].
    pub(super) fn admit(&mut self, attempt: &Attempt, now: SystemTime) -> bool {
        self.seen
            .retain(|_, at| now.duration_since(*at).is_ok_and(|age| age < REPEAT_WINDOW));
        if self.seen.contains_key(attempt) {
            return false;
        }
        self.seen.insert(attempt.clone(), now);
        true
    }

    pub(super) fn withdraw(&mut self, attempt: &Attempt) {
        self.seen.remove(attempt);
    }

    /// Whether the host may continue the chat by itself once more.
    pub(super) fn may_continue(&self, session_id: &str) -> bool {
        self.streaks
            .get(session_id)
            .is_none_or(|streak| streak.count < MAX_AUTO_CONTINUATIONS)
    }

    /// The host is about to continue the chat. A limit that turn reaches is
    /// a new one.
    pub(super) fn continuing(&mut self, session_id: &str) {
        self.seen
            .retain(|attempt, _| attempt.session_id != session_id);
        let streak = self.streaks.entry(session_id.to_string()).or_default();
        streak.count += 1;
        streak.expected = true;
    }

    /// A turn of the chat started. Any turn but the expected continuation
    /// ends the streak.
    pub(super) fn turn_started(&mut self, session_id: &str) {
        if let Some(streak) = self.streaks.get_mut(session_id) {
            if !std::mem::take(&mut streak.expected) {
                self.streaks.remove(session_id);
            }
        }
    }

    pub(super) fn end_streak(&mut self, session_id: &str) {
        self.streaks.remove(session_id);
    }

    /// Forget everything about the chat.
    pub(super) fn forget(&mut self, session_id: &str) {
        self.seen
            .retain(|attempt, _| attempt.session_id != session_id);
        self.streaks.remove(session_id);
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
