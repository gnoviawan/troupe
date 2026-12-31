//! The `session/load` of a history import: how long it may take, and what
//! happens to one the import gave up on.
//!
//! The agent replays the whole chat before it answers, so a long chat takes a
//! while. The import waits for as long as the replay moves. When it gives up,
//! the agent still works on the request and sends the rest of the history
//! later. The host keeps waiting for that answer with the session's replay
//! window open: the late updates are dropped, and another import of the
//! session is refused, as it would record them a second time.

use std::future::Future;
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use parking_lot::Mutex;

use crate::acp::session::DriverState;

/// The longest an import waits for one `session/load`, however much it moves.
/// A client whose own timer is shorter sees a timeout, and finds the chat in its
/// history once the host is through.
pub(super) const IMPORT_LOAD_CAP: Duration = Duration::from_secs(300);
/// How long the host waits on a load an import gave up on: without an update,
/// and in total. An agent that never answers would else stay busy for good.
const LATE_LOAD_IDLE: Duration = Duration::from_secs(600);
const LATE_LOAD_CAP: Duration = Duration::from_secs(3_600);

/// How long a `session/load` or `session/resume` may take.
#[derive(Clone, Copy)]
pub(super) enum ReopenLimit<'a> {
    /// This long in total.
    Total(Duration),
    /// `idle` without a replayed update, and `cap` in total.
    Replaying {
        idle: Duration,
        cap: Duration,
        state: &'a Mutex<DriverState>,
        session_id: &'a str,
    },
}

impl<'a> ReopenLimit<'a> {
    /// The limit of an import. A reopen limit the user set above the cap wins.
    pub(super) fn importing(
        idle: Duration,
        state: &'a Mutex<DriverState>,
        session_id: &'a str,
    ) -> Self {
        Self::Replaying {
            idle,
            cap: IMPORT_LOAD_CAP.max(idle),
            state,
            session_id,
        }
    }

    /// The limit of a load an import gave up on.
    pub(super) fn late(state: &'a Mutex<DriverState>, session_id: &'a str) -> Self {
        Self::Replaying {
            idle: LATE_LOAD_IDLE,
            cap: LATE_LOAD_CAP,
            state,
            session_id,
        }
    }

    /// The output of `work`, or how long it was waited for without one.
    pub(super) async fn run<T>(self, work: impl Future<Output = T>) -> Result<T, Duration> {
        let (idle, cap, state, session_id) = match self {
            Self::Total(limit) => {
                return tokio::time::timeout(limit, work).await.map_err(|_| limit)
            }
            Self::Replaying {
                idle,
                cap,
                state,
                session_id,
            } => (idle, cap, state, session_id),
        };
        let started = tokio::time::Instant::now();
        let mut work = std::pin::pin!(work);
        let deadline = || {
            let last = state.lock().last_import_update(session_id);
            let last = last.map_or(started, |at| at.max(started));
            (last + idle).min(started + cap)
        };
        loop {
            let until = deadline();
            if let Ok(output) = tokio::time::timeout_at(until, work.as_mut()).await {
                return Ok(output);
            }
            // An update that came meanwhile moved it.
            if deadline() <= until {
                return Err(started.elapsed());
            }
        }
    }
}

type Answer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Keeps a request to the agent alive when whoever waited for it gave up.
/// Dropping it would drop the answer, the only sign that the replay is over.
pub(super) struct KeptRequest<'a, T>(Mutex<Option<Answer<'a, T>>>);

impl<'a, T> KeptRequest<'a, T> {
    pub(super) fn new() -> Self {
        Self(Mutex::new(None))
    }

    /// Wait for `request`. When this is dropped before the answer, the request
    /// stays here for [`Self::take`].
    pub(super) async fn wait_for(&self, request: impl Future<Output = T> + Send + 'a) -> T {
        *self.0.lock() = Some(Box::pin(request));
        std::future::poll_fn(|cx| {
            let mut kept = self.0.lock();
            let Some(request) = kept.as_mut() else {
                return Poll::Pending;
            };
            let answer = request.as_mut().poll(cx);
            if answer.is_ready() {
                *kept = None;
            }
            answer
        })
        .await
    }

    /// The request that is still unanswered.
    pub(super) fn take(&self) -> Option<Answer<'a, T>> {
        self.0.lock().take()
    }
}

#[cfg(test)]
#[path = "import_load_tests.rs"]
mod tests;
