//! Reopens in flight: what keeps prompt turns out of a session meanwhile, and
//! what happens to a reopen whose session is closed before the agent answers.

use std::future::Future;
use std::sync::Arc;

use parking_lot::Mutex;

use super::{DriverState, ReopenRefused};

/// The reopens of one session that are in flight.
#[derive(Debug, Default)]
pub(super) struct Reopens {
    pub(super) count: usize,
    /// How often the session was closed or deleted while one was in flight.
    pub(super) closes: u64,
}

/// RAII guard holding a session's reopen reservation (see
/// [`DriverState::reopen_reservations`]).
///
/// Created by the manager's `session/load` / `session/resume` handlers at
/// admission time — BEFORE the durable-writer reinstall await — so a prompt
/// turn cannot start while the reopen prepares; the replay window (which
/// suppresses replayed updates before fan-out) is opened separately via
/// [`ReplayWindowGuard`] immediately before the ACP request is sent. Dropped
/// when the reopen task finishes (success, agent error, timeout, or early
/// return alike), so the reservation covers exactly the reopen's in-flight
/// lifetime. Ref-counted: overlapping reopens of one session keep the
/// reservation until the last guard drops.
/// Admission is refused while a prompt turn is active for the session
/// (`try_new` returns the refusal): the caller must fail the reopen instead of
/// racing history replay against a live turn.
///
/// NEVER drop this guard while holding the `DriverState` lock on the same
/// thread: `Drop` locks the (non-reentrant) `parking_lot` mutex, which would
/// deadlock.
pub(crate) struct ReopenReservation {
    state: Arc<Mutex<DriverState>>,
    session_id: String,
    /// [`Reopens::closes`] when this reopen began.
    closes: u64,
}

impl ReopenReservation {
    /// Reserve `session_id` for an in-flight reopen (or add a reference to an
    /// existing reservation). Reserves nothing when a prompt turn is active for
    /// the session or it is being closed.
    pub(crate) fn try_new(
        state: Arc<Mutex<DriverState>>,
        session_id: String,
    ) -> Result<Self, ReopenRefused> {
        let mut driver = state.lock();
        driver.try_begin_reopen_reservation(&session_id)?;
        let closes = driver.reopen_reservations[&session_id].closes;
        drop(driver);
        Ok(Self {
            state,
            session_id,
            closes,
        })
    }

    /// Whether the session was closed or deleted since this reopen began. The
    /// agent answers in order, so a close that waits behind a slow reopen can
    /// reach its limit first. The answer to the reopen then says nothing: the
    /// agent closes the session next.
    fn is_overtaken(&self) -> bool {
        let driver = self.state.lock();
        let reopens = driver.reopen_reservations.get(&self.session_id);
        reopens.is_some_and(|reopens| reopens.closes != self.closes)
    }

    /// The agent's `answer`, or an error when the session was closed
    /// meanwhile, so the host does not record it as live again. After a close
    /// the agent is not even asked.
    pub(crate) async fn unless_closed<T>(
        &self,
        answer: impl Future<Output = Result<T, agent_client_protocol::Error>>,
    ) -> Result<T, agent_client_protocol::Error> {
        let closed = || Err(agent_client_protocol::Error::internal_error());
        if self.is_overtaken() {
            return closed();
        }
        let answer = answer.await;
        if self.is_overtaken() {
            return closed();
        }
        answer
    }

    /// What the caller of the reopen hears: `result`, or that the session was
    /// closed meanwhile.
    pub(crate) fn settle<T>(&self, result: Result<T, String>) -> Result<T, String> {
        if self.is_overtaken() {
            return Err(ReopenRefused::Closing.message(&self.session_id));
        }
        result
    }

    /// Whether a later reopen has the session now, so its writer is not this
    /// one's to give back.
    pub(crate) fn is_replaced(&self) -> bool {
        self.is_overtaken() && {
            let driver = self.state.lock();
            let reopens = driver.reopen_reservations.get(&self.session_id);
            driver.session_roots.contains_key(&self.session_id)
                || reopens.is_some_and(|reopens| reopens.count > 1)
        }
    }
}

impl Drop for ReopenReservation {
    fn drop(&mut self) {
        self.state
            .lock()
            .finish_reopen_reservation(&self.session_id);
    }
}
