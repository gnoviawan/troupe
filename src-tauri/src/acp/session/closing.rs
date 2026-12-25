//! Keeps a session free of new turns while its close or delete cleans up.
//!
//! The cleanup waits for the approval ledger before it ends the session's
//! turn bookkeeping. A prompt admitted during that wait would lose its turn
//! marker to the cleanup and run on as "idle".

use parking_lot::Mutex;

use super::DriverState;

/// While one lives, the session starts no turn and no reopen. A turn that
/// already runs goes on: the cleanup ends it.
///
/// Dropping it locks the driver state, so never drop it while holding that
/// lock on the same thread.
pub(crate) struct ClosingReservation<'a> {
    state: &'a Mutex<DriverState>,
    session_id: &'a str,
}

impl<'a> ClosingReservation<'a> {
    #[must_use]
    pub(crate) fn new(state: &'a Mutex<DriverState>, session_id: &'a str) -> Self {
        let mut driver = state.lock();
        *driver.closing.entry(session_id.to_string()).or_default() += 1;
        Self { state, session_id }
    }
}

impl Drop for ClosingReservation<'_> {
    fn drop(&mut self) {
        let mut driver = self.state.lock();
        let Some(guards) = driver.closing.get_mut(self.session_id) else {
            return;
        };
        *guards -= 1;
        if *guards == 0 {
            driver.closing.remove(self.session_id);
        }
    }
}
