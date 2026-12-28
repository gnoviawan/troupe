//! Permission requests taken out of the driver state because their turn, chat
//! or agent ended, while the agent still waits for each answer.
//!
//! Ending them writes the approval ledger, so it is not part of the drain:
//! the driver's updates, commands and permission requests all need the state
//! lock the drain runs under. Bind the drained value first (`let drained =
//! state.lock().drain_session(..);`) and end it in the next statement; in one
//! expression the lock lives until the write is done.
//!
//! While a close or a delete does this, [`ClosingReservation`] keeps new turns
//! out of the session.

use std::sync::Arc;

use agent_client_protocol::schema::v1::{RequestPermissionOutcome, RequestPermissionResponse};
use parking_lot::Mutex;

use super::{DriverState, PendingPermission};
use crate::crew::CrewStore;

/// Drained requests by id. [`Self::cancel`] and [`Self::cancel_now`] save that
/// they expired before the agent hears it. Clients see them go after that too,
/// with one exception: a Stop or a close also starts the grace of the turn, 5
/// seconds. When the write takes longer, the turn ends first, and the ledger
/// says "pending" until the write is done. Nothing can be allowed meanwhile:
/// the requests left the driver state, and no prompt starts before the write
/// is done. The turn does not wait for it, so a disk that hangs cannot keep a
/// stopped turn open. Dropping them is no way to end them: it only keeps the
/// agent from waiting forever.
pub(crate) struct DrainedPermissions(Vec<(String, PendingPermission)>);

impl DrainedPermissions {
    pub(super) fn new(drained: Vec<(String, PendingPermission)>) -> Self {
        Self(drained)
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Expire and cancel the requests. The write runs on another thread, so
    /// the agent's own thread goes on with its other work.
    pub(crate) async fn cancel(self) {
        let recorded = self.recorded();
        if let Some((store, ids)) = recorded {
            let saved = tokio::task::spawn_blocking(move || expire(&store, &ids)).await;
            if saved.is_err() {
                log::warn!("[crew-approvals] saving the expired requests did not finish");
            }
        }
    }

    /// [`Self::cancel`] on this thread, for the ends that cannot wait or have
    /// no other work left.
    pub(crate) fn cancel_now(self) {
        if let Some((store, ids)) = self.recorded() {
            expire(&store, &ids);
        }
    }

    /// The ledger and the drained ids, when it holds one of them open. An
    /// entry that is still being written is expired by its writer (see
    /// `RequestStore::record_delivery`).
    fn recorded(&self) -> Option<(Arc<CrewStore>, Vec<String>)> {
        let ids: Vec<String> = self.0.iter().map(|(id, _)| id.clone()).collect();
        let store = crate::crew::installed().filter(|_| !ids.is_empty())?;
        store.requests.holds_open(&ids).then_some((store, ids))
    }
}

impl Drop for DrainedPermissions {
    fn drop(&mut self) {
        for (_, permission) in self.0.drain(..) {
            let _ = permission.responder.respond(RequestPermissionResponse::new(
                RequestPermissionOutcome::Cancelled,
            ));
        }
    }
}

/// Holds a session from the moment its close or delete starts until it is
/// answered. While one lives, the session starts no turn and no reopen: the
/// cleanup would take the turn marker of a new turn, which then runs on as
/// "idle". A turn that already runs goes on, and the cleanup ends it.
///
/// Drop it before the answer is sent, or a reopen that follows is refused.
/// Dropping locks the driver state, so never do it while holding that lock.
pub(crate) struct ClosingReservation {
    state: Arc<Mutex<DriverState>>,
    session_id: String,
}

impl ClosingReservation {
    #[must_use]
    pub(crate) fn new(state: Arc<Mutex<DriverState>>, session_id: String) -> Self {
        let shared = Arc::clone(&state);
        let mut driver = shared.lock();
        Self::within(&mut driver, state, session_id)
    }

    /// The same in one step with a check: `driver` is the locked `state`.
    pub(super) fn within(
        driver: &mut DriverState,
        state: Arc<Mutex<DriverState>>,
        session_id: String,
    ) -> Self {
        *driver.closing.entry(session_id.clone()).or_default() += 1;
        Self { state, session_id }
    }

    /// The same for a session nobody uses. The check and the reservation are
    /// one step, so a prompt is either running, and the reason is returned, or
    /// rejected.
    pub(crate) fn of_idle(
        state: Arc<Mutex<DriverState>>,
        session_id: String,
    ) -> Result<Self, &'static str> {
        {
            let mut driver = state.lock();
            if let Some(work) = driver.busy_with(&session_id) {
                return Err(work);
            }
            driver.closing.insert(session_id.clone(), 1);
        }
        Ok(Self { state, session_id })
    }
}

impl Drop for ClosingReservation {
    fn drop(&mut self) {
        let mut driver = self.state.lock();
        let Some(guards) = driver.closing.get_mut(&self.session_id) else {
            return;
        };
        *guards -= 1;
        if *guards == 0 {
            driver.closing.remove(&self.session_id);
        }
    }
}

/// Why a session takes no reopen now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReopenRefused {
    /// A prompt turn runs. Clients attach to it and show the chat as working
    /// until it ends.
    TurnActive,
    /// The session is being closed or deleted. When that fails nothing tells
    /// the clients, so they must not wait for a turn to end.
    Closing,
}

impl ReopenRefused {
    /// The error the caller gets. Clients match on the code before the colon.
    pub(crate) fn message(self, session_id: &str) -> String {
        match self {
            Self::TurnActive => format!("ACP_REOPEN_TURN_ACTIVE: session {session_id}"),
            Self::Closing => "ACP_SESSION_CLOSING: this chat is being closed or deleted. \
                              Open it again in a moment."
                .to_string(),
        }
    }
}

fn expire(store: &CrewStore, ids: &[String]) {
    if store.requests.expire(ids).is_err() {
        log::warn!("[crew-approvals] responder expiry could not be saved");
    }
}

/// Expire and cancel what `session_id` still asks. Called while its turn
/// still counts as active, so no later turn starts before this one's requests
/// are over.
pub(crate) async fn cancel_permissions(state: &Mutex<DriverState>, session_id: &str) {
    let drained = state.lock().drain_session(session_id);
    drained.cancel().await;
}
