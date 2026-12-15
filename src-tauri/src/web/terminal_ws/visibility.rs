//! The host's "hidden" state, voted by `/terminal/ws` connections.
//!
//! The desktop's one window sets the host hidden with `terminal_set_visibility`
//! (pauses PTY, cwd and git polling and defers PTY kills). A server has many
//! clients, so no single client may hide the host from the others: every
//! authenticated connection holds a vote that starts visible, `set_visibility`
//! changes it, and the host is hidden only while at least one connection is
//! open and all of them voted hidden. A connection that never reports counts as
//! visible; a closed connection loses its vote, so a client that vanished while
//! hidden cannot leave the host paused.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;

static NEXT_VOTE_ID: AtomicU64 = AtomicU64::new(1);

/// Applies the aggregate state to the host: `true` is hidden.
pub(crate) type ApplyHidden = Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Default)]
struct Votes {
    visible_by_connection: HashMap<u64, bool>,
    /// What the host was last told.
    hidden: bool,
}

/// The votes of one host's `/terminal/ws` connections.
#[derive(Clone, Default)]
pub struct HostVisibility {
    votes: Arc<Mutex<Votes>>,
}

impl HostVisibility {
    /// Register a connection as visible. The vote ends when the returned guard drops.
    #[must_use]
    pub(crate) fn register(&self, apply: ApplyHidden) -> VisibilityVote {
        let connection = NEXT_VOTE_ID.fetch_add(1, Ordering::Relaxed);
        // A new visible vote un-hides a host the others had all hidden.
        self.change(&apply, "a connection opened", |votes| {
            votes.visible_by_connection.insert(connection, true);
        });
        VisibilityVote {
            host: self.clone(),
            connection,
            apply,
        }
    }

    /// Whether the host is hidden right now.
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.votes.lock().hidden
    }

    /// Change the votes and, when the aggregate moved, tell the host — under the
    /// one lock, so two connections' changes reach the host in the order they
    /// were committed and an older state never lands after a newer one.
    fn change(&self, apply: &ApplyHidden, why: &'static str, edit: impl FnOnce(&mut Votes)) {
        let mut votes = self.votes.lock();
        edit(&mut votes);
        if let Some(hidden) = Self::settle(&mut votes) {
            tracing::info!(target: "termul::web::terminal_ws", hidden, why, "host visibility changed");
            apply(hidden);
        }
    }

    fn settle(votes: &mut Votes) -> Option<bool> {
        let hidden = !votes.visible_by_connection.is_empty()
            && votes.visible_by_connection.values().all(|v| !v);
        (hidden != votes.hidden).then(|| {
            votes.hidden = hidden;
            hidden
        })
    }
}

/// One connection's vote. Dropping it withdraws the vote.
pub(crate) struct VisibilityVote {
    host: HostVisibility,
    connection: u64,
    apply: ApplyHidden,
}

impl VisibilityVote {
    /// Change this connection's vote; the host follows the aggregate.
    pub(crate) fn set_visible(&self, visible: bool) {
        let connection = self.connection;
        self.host
            .change(&self.apply, "a connection voted", |votes| {
                if let Some(vote) = votes.visible_by_connection.get_mut(&connection) {
                    *vote = visible;
                }
            });
    }
}

impl Drop for VisibilityVote {
    fn drop(&mut self) {
        let connection = self.connection;
        self.host
            .change(&self.apply, "a connection closed", |votes| {
                votes.visible_by_connection.remove(&connection);
            });
    }
}

/// The closure that sets the PTY manager and both trackers. The git tracker
/// refreshes on becoming visible, which runs commands, so it goes to the
/// blocking pool.
pub(crate) fn host_applier(state: &crate::web::ws::AppState) -> ApplyHidden {
    let pty = Arc::clone(&state.pty);
    let cwd = Arc::clone(&state.cwd_tracker);
    let git = Arc::clone(&state.git_tracker);
    Arc::new(move |hidden| {
        pty.set_hidden(hidden);
        cwd.set_visibility(!hidden);
        let git = Arc::clone(&git);
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn_blocking(move || git.set_visibility(!hidden));
            }
            Err(_) => git.set_visibility(!hidden),
        }
    })
}

#[cfg(test)]
#[path = "visibility_tests.rs"]
mod tests;
