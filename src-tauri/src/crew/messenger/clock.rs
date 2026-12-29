//! What time it is for the messenger, and how long it waits before it tells
//! something that nobody asked for there. Tests move the time by hand
//! ([`test`]), so none of them waits.

/// So long news wait: whoever sits at the computer has read them there by then.
#[cfg(not(test))]
const PATIENCE_MS: i64 = 30_000;

/// Unix milliseconds, as everything here counts them.
pub(super) fn now() -> i64 {
    let now = i64::try_from(crate::crew::store::now_ms()).unwrap_or(i64::MAX);
    now.saturating_add(ahead_ms())
}

#[cfg(not(test))]
pub(super) const fn patience_ms() -> i64 {
    PATIENCE_MS
}

#[cfg(not(test))]
const fn ahead_ms() -> i64 {
    0
}

#[cfg(test)]
use test::{ahead_ms, patience_ms as patience_in_test};

#[cfg(test)]
pub(super) fn patience_ms() -> i64 {
    patience_in_test()
}

/// The clock of one test, on its own thread. Use a current-thread runtime.
#[cfg(test)]
pub(super) mod test {
    use std::cell::Cell;

    thread_local! {
        static AHEAD_MS: Cell<i64> = const { Cell::new(0) };
        static PATIENCE_MS: Cell<i64> = const { Cell::new(0) };
    }

    pub(super) fn ahead_ms() -> i64 {
        AHEAD_MS.get()
    }

    pub(super) fn patience_ms() -> i64 {
        PATIENCE_MS.get()
    }

    /// The time is the real one, and news do not wait.
    pub(crate) fn begins() {
        AHEAD_MS.set(0);
        PATIENCE_MS.set(0);
    }

    pub(crate) fn goes_on(ms: i64) {
        AHEAD_MS.set(AHEAD_MS.get() + ms);
    }

    pub(crate) fn waits(ms: i64) {
        PATIENCE_MS.set(ms);
    }
}
