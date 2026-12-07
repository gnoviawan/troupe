//! Deferred teardown for agents given an exit grace longer than the default
//! ([`super::TreeKillAgent::with_exit_grace`]): the dropped [`super::TreeGuard`]
//! hands the running process to a short-lived thread that lets it exit on its
//! own before terminating its tree.

use std::sync::Arc;
use std::time::Duration;

/// How often a deferred teardown checks whether the agent has exited.
const EXIT_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Poll `exited` until it reports an exit or `grace` runs out. Returns whether
/// the process exited in time. Runs on the deferred-teardown thread.
pub(super) fn wait_for_exit_within(grace: Duration, mut exited: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + grace;
    loop {
        if exited() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(EXIT_POLL_INTERVAL);
    }
}

/// Run `teardown` on its own thread; if the thread cannot start, run it here
/// so the tree is still terminated.
pub(super) fn spawn_deferred_teardown(pid: u32, teardown: impl FnOnce() + Send + 'static) {
    let teardown = Arc::new(parking_lot::Mutex::new(Some(teardown)));
    let on_thread = teardown.clone();
    let spawned = std::thread::Builder::new()
        .name(format!("acp-agent-exit-{pid}"))
        .spawn(move || {
            if let Some(teardown) = on_thread.lock().take() {
                teardown();
            }
        });
    if let Err(error) = spawned {
        log::warn!("[acp] could not start the exit-grace thread for agent process {pid}: {error}");
        if let Some(teardown) = teardown.lock().take() {
            teardown();
        }
    }
}

/// Log the outcome of a deferred teardown.
pub(super) fn log_deferred_exit(pid: u32, grace: Duration, exited: bool) {
    if exited {
        log::debug!("[acp] agent process {pid} exited on its own within {grace:?}");
    } else {
        log::warn!(
            "[acp] agent process {pid} did not exit within {grace:?} after its connection closed; terminating its tree"
        );
    }
}
