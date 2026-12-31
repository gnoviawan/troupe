//! Reopens in flight: what keeps prompt turns out of a session meanwhile, and
//! what happens to a reopen whose session is closed before the agent answers.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;

use super::{ClosingReservation, DriverState, ReopenRefused};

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
    /// The agent answered that it has the session.
    accepted: AtomicBool,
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
            accepted: AtomicBool::new(false),
        })
    }

    /// Whether the session was closed or deleted since this reopen began. A
    /// close that waits behind a slow reopen can reach its limit first, and an
    /// agent that works on both at once can answer the close first. The agent
    /// may then have the session although the host closed it, see
    /// [`Self::close_again`].
    pub(crate) fn is_overtaken(&self) -> bool {
        self.is_overtaken_in(&self.state.lock())
    }

    fn is_overtaken_in(&self, driver: &DriverState) -> bool {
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
        self.accepted.store(answer.is_ok(), Ordering::Relaxed);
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
        self.is_replaced_in(&self.state.lock())
    }

    fn is_replaced_in(&self, driver: &DriverState) -> bool {
        let reopens = driver.reopen_reservations.get(&self.session_id);
        self.is_overtaken_in(driver)
            && (driver.session_roots.contains_key(&self.session_id)
                || reopens.is_some_and(|reopens| reopens.count > 1))
    }

    /// `Some` when the agent took this reopen, but the session was closed
    /// meanwhile and nobody has opened it since. The agent may have opened it
    /// after it answered the close, and would keep it until it stops. No turn
    /// and no reopen starts while the caller holds the reservation and asks for
    /// another close.
    ///
    /// In two rare cases the agent still keeps the session until it stops: it
    /// answers after the limit of the reopen (60 seconds by default), when
    /// nobody listens any more, or a newer reopen is in flight now and fails
    /// later.
    pub(crate) fn close_again(&self) -> Option<ClosingReservation> {
        let mut driver = self.state.lock();
        let is_left = self.accepted.load(Ordering::Relaxed)
            && self.is_overtaken_in(&driver)
            && !self.is_replaced_in(&driver);
        is_left.then(|| {
            let state = Arc::clone(&self.state);
            ClosingReservation::within(&mut driver, state, self.session_id.clone())
        })
    }
}

impl Drop for ReopenReservation {
    fn drop(&mut self) {
        self.state
            .lock()
            .finish_reopen_reservation(&self.session_id);
    }
}
