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
        self.settle_agents_tray();
        if !visible {
            return (false, None);
        }
        let wall = ui::chat::subagents::now_ms();
        // A stop the agent never confirmed frees its button (15 s); a detail line held back for
        // 500 ms shows its newest text; a reveal ring that ran its course leaves the card.
        let stops_expired = self.session.chat.reader.expire_stops(wall) | self.session.chat.reader.expire_ring(wall);
        let open = self.open_tray_sessions();
        if open.is_empty() {
            // No rows on screen: nothing holds a detail line back.
            self.session.chat.reader.forget_details();
        }
        let (mut shown, mut next_ms): (Vec<u64>, Option<f64>) = (Vec::new(), None);
        for session_id in self.drawn_chats() {
            let (seconds, next) = ui::chat::agents_tray::clock(&self.session.chat.acp, &session_id, wall, open.contains(&session_id));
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
        let due = [self.session.chat.reader.stop_due(wall), self.session.chat.reader.detail_throttle_due(wall), self.session.chat.reader.ring_due(wall)];
        for due in due.into_iter().flatten() {
            next_ms = Some(next_ms.map_or(due, |n| n.min(due)));
        }
        let changed = stops_expired || shown != self.session.chat.subagent_clock || self.session.chat.reader.detail_throttle_due(wall).is_some_and(|ms| ms <= 0.0);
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
