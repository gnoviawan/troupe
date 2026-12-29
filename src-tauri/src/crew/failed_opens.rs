//! When a chat that is not personal is given up although its agent never said
//! that the session is lost. An agent may tell that in words the host does not
//! know, and then the member would never answer there again.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

/// How often such a chat has to fail in a row.
const TRIES: u32 = 3;
/// How long after the first failure it is given up at the earliest. An agent
/// that cannot reach its service for a while keeps its sessions.
const SPAN: Duration = Duration::from_secs(30 * 60);

/// The chats that did not open at their last try. Only in memory: a host that
/// starts again counts anew.
pub(super) struct FailedOpens {
    pub(super) span: Duration,
    /// When each failed first and how often since.
    chats: Mutex<HashMap<String, (Instant, u32)>>,
}

impl Default for FailedOpens {
    fn default() -> Self {
        Self {
            span: SPAN,
            chats: Mutex::default(),
        }
    }
}

impl FailedOpens {
    /// Counts a failure of `chat` at `now`. Answers whether to give it up.
    pub(super) fn failed(&self, chat: &str, now: Instant) -> bool {
        let mut chats = self.chats.lock();
        let (first, times) = chats.entry(chat.to_string()).or_insert((now, 0));
        *times += 1;
        *times >= TRIES && now.duration_since(*first) >= self.span
    }

    /// `chat` opened, or another one took its place.
    pub(super) fn forget(&self, chat: &str) {
        self.chats.lock().remove(chat);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_given_up_after_a_few_failures_in_a_row_over_a_longer_time() {
        let opens = FailedOpens::default();
        let start = Instant::now();
        let failed = |chat: &str, after: Duration| opens.failed(chat, start + after);
        let soon = Duration::from_secs(60);
        for _ in 0..5 {
            assert!(!failed("impatient", soon), "often, but all at once");
        }
        assert!(failed("impatient", soon + SPAN));

        assert!(!failed("rare", Duration::ZERO));
        assert!(!failed("rare", SPAN * 2), "long ago, but only twice");
        assert!(failed("rare", SPAN * 3));

        opens.forget("rare");
        assert!(!failed("rare", SPAN * 4), "it opened in between");
    }
}
