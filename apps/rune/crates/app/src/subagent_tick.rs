//! Running subagents' elapsed timers, and OpenCode retry countdowns, in the chats on screen. Each poll compares what the drawn
//! chats' timers show with the last poll and reports a change when one turned over, so the
//! view rebuilds; it wakes again at the next turnover. No running subagent on screen, no wake.
//! "On screen" is what the last view build drew (`ChatUi::drawn`), not a second guess at it.
//! A window that is not visible draws no frames, so `drawn` goes stale: it neither changes nor
//! wakes until the visibility wake, whose poll reads the timers afresh.

use crate::State;

impl State {
    /// The chats the last view build drew a body for.
    pub(crate) fn drawn_chats(&self) -> Vec<String> {
        self.session.chat.drawn.borrow().clone()
    }

    /// Whether a drawn chat's running subagent timer turned over since the last poll, and when
    /// (in `now`'s clock) the next one does. Nothing while the window is not `visible`.
    pub(crate) fn subagent_clock_tick(&mut self, now: f64, visible: bool) -> (bool, Option<f64>) {
        self.settle_subagents_panel();
        if !visible {
            return (false, None);
        }
        let wall = ui::chat::subagents::now_ms();
        let (mut shown, mut next_ms): (Vec<u64>, Option<f64>) = (Vec::new(), None);
        for session_id in self.drawn_chats() {
            let (seconds, next) = ui::chat::subagents::clock(&self.session.chat.acp, &session_id, wall);
            shown.extend(seconds);
            next_ms = match (next_ms, next) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            // An OpenCode retry counting down on the chat's "Working…" line ticks the same
            // way: its shown seconds join the compared list (#2951).
            // Only while the turn runs: the line is hidden otherwise, and a failed or closed
            // turn keeps its notice.
            let notice = ui::chat::turn_active(&self.session.chat.acp, &session_id)
                .then(|| self.session.chat.acp.sessions.get(&session_id).and_then(|s| s.opencode_notice.as_ref()))
                .flatten();
            if let Some(tick) = notice.and_then(|n| n.next_tick_ms(wall)) {
                let left = notice.and_then(|n| n.retry_at).map_or(0.0, |at| ((at - wall) / 1000.0).ceil());
                shown.push(left as u64);
                next_ms = Some(next_ms.map_or(tick, |ms: f64| ms.min(tick)));
            }
        }
        let changed = shown != self.session.chat.subagent_clock;
        if shown.is_empty() != self.session.chat.subagent_clock.is_empty() {
            log::debug!("[subagents] running timers on screen: {}", shown.len());
        }
        if changed {
            self.session.chat.subagent_clock = shown;
        }
        // A hair past the turnover, so the next poll reads the new label.
        (changed, next_ms.map(|ms| now + ms / 1000.0 + 0.002))
    }
}
