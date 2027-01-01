//! How soon a terminal's next piece of output goes out.
//!
//! Every message costs the host about the same, whatever its size, so output that goes on and on
//! is collected for [`FLUSH_STEADY`]. But an echo or a redraw comes in several parts, and the last
//! one counts. So after a pause a few pieces may follow each other at [`FLUSH_INTERVAL`]. And a
//! program that prints as fast as it can would fill the buffer ([`MAX_PENDING`]) if it was
//! collected for long, and lose output.

use super::*;

/// Between two pieces that follow each other after a pause.
pub(super) const FLUSH_INTERVAL: Duration = Duration::from_millis(4);
/// Between two pieces of output that goes on.
pub(super) const FLUSH_STEADY: Duration = Duration::from_millis(16);
/// How many pieces go out quickly after a pause. Each [`FLUSH_STEADY`] without one earns one back.
pub(super) const FLUSH_QUICK: u32 = 3;

#[derive(Default)]
pub(super) struct FlushPace {
    /// Until when the pieces so far would last at the steady pace.
    lasts: Option<Instant>,
}

impl FlushPace {
    /// A piece of `bytes` went out at `now`: how long to collect before the next one.
    pub(super) fn sent(&mut self, now: Instant, bytes: usize) -> Duration {
        let lasts = self.lasts.map_or(now, |lasts| lasts.max(now)) + FLUSH_STEADY;
        // Large pieces don't wait for it, so without a limit it would grow as long as they come.
        let lasts = lasts.min(now + FLUSH_STEADY * FLUSH_QUICK);
        self.lasts = Some(lasts);
        if bytes > MAX_CHUNK {
            return FLUSH_INTERVAL;
        }
        (lasts - now)
            .saturating_sub(FLUSH_STEADY * (FLUSH_QUICK - 1))
            .max(FLUSH_INTERVAL)
    }
}

#[cfg(test)]
#[path = "flush_pace_tests.rs"]
mod tests;
