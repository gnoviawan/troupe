//! The limits the supervisor acted on, so it acts once per chat, Account and
//! window.

use std::time::{Duration, SystemTime};

use super::SHORTEST_WINDOW;

/// Two reports of one window can name reset times a little apart.
const SAME_RESET: Duration = Duration::from_secs(60);

struct Attempt {
    session_id: String,
    account_id: String,
    resets_at: Option<SystemTime>,
    until: SystemTime,
}

fn same_reset(a: Option<SystemTime>, b: Option<SystemTime>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.duration_since(b).unwrap_or_else(|e| e.duration()) <= SAME_RESET,
        (None, None) => true,
        _ => false,
    }
}

#[derive(Default)]
pub(super) struct Attempts(Vec<Attempt>);

impl Attempts {
    /// Whether this limit was acted on and still holds at `now`.
    pub(super) fn seen(
        &mut self,
        session_id: &str,
        account_id: &str,
        resets_at: Option<SystemTime>,
        now: SystemTime,
    ) -> bool {
        self.0.retain(|attempt| attempt.until > now);
        self.0.iter().any(|attempt| {
            attempt.session_id == session_id
                && attempt.account_id == account_id
                && same_reset(attempt.resets_at, resets_at)
        })
    }

    /// Note a limit that was acted on. It holds until its reset, or for the
    /// shortest window when the reset is unknown.
    pub(super) fn record(
        &mut self,
        session_id: &str,
        account_id: &str,
        resets_at: Option<SystemTime>,
        now: SystemTime,
    ) {
        self.0.push(Attempt {
            session_id: session_id.to_string(),
            account_id: account_id.to_string(),
            resets_at,
            until: resets_at.unwrap_or(now + SHORTEST_WINDOW),
        });
    }
}

#[cfg(test)]
#[path = "attempts_tests.rs"]
mod tests;
