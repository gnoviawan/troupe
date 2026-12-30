//! Server startup/shutdown lifecycle for the host Web Push dispatcher.
//!
//! Leases deduplicate by canonical state directory so standalone `serve`,
//! secondary remote listeners (`listeners_api`), desktop app setup, and
//! desktop shared-live (`remote/host`) share one dispatcher per state dir,
//! never create files when no subscriptions exist, and cancel cleanly when
//! the last lease stops.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::web::auth::principal::normalized_state_dir;

use super::dispatcher::Dispatcher;
use super::events::{self, Listener};

const SHUTDOWN_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

struct ActiveHost {
    refs: usize,
    dispatcher: Option<Arc<dyn Listener>>,
    cancel: CancellationToken,
    task: Option<JoinHandle<()>>,
}

fn active_hosts() -> &'static Mutex<HashMap<PathBuf, ActiveHost>> {
    static HOSTS: OnceLock<Mutex<HashMap<PathBuf, ActiveHost>>> = OnceLock::new();
    HOSTS.get_or_init(Mutex::default)
}

/// Owned handle keeping one host's push dispatcher alive until stopped.
pub struct PushDispatcherLease {
    key: Option<PathBuf>,
}

impl PushDispatcherLease {
    /// Start (or join) the push dispatcher for `state_dir` on the current Tokio runtime.
    #[must_use]
    pub fn start(state_dir: &Path) -> Self {
        Self::start_on(state_dir, &Handle::current())
    }

    /// Start (or join) the push dispatcher for `state_dir` on `runtime`.
    #[must_use]
    pub fn start_on(state_dir: &Path, runtime: &Handle) -> Self {
        if state_dir.as_os_str().is_empty() {
            return Self { key: None };
        }
        let key = normalized_state_dir(state_dir);
        let mut hosts = active_hosts().lock();
        if let Some(entry) = hosts.get_mut(&key) {
            entry.refs += 1;
            return Self { key: Some(key) };
        }
        let dispatcher = Dispatcher::for_state_dir(state_dir.to_path_buf());
        let listener: Arc<dyn Listener> = dispatcher.clone();
        events::register(&listener);
        let cancel = CancellationToken::new();
        let worker_cancel = cancel.clone();
        let task = runtime.spawn(async move {
            dispatcher.run(worker_cancel).await;
        });
        hosts.insert(
            key.clone(),
            ActiveHost {
                refs: 1,
                dispatcher: Some(listener),
                cancel,
                task: Some(task),
            },
        );
        tracing::info!(target: "termul::web::push", "push dispatcher started");
        Self { key: Some(key) }
    }

    /// Release this lease and, when it was the last lease for its state
    /// directory, cancel and await the dispatcher task cleanly.
    pub async fn stop(mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        if let Some(mut entry) = release_key(&key) {
            if let Some(mut task) = entry.task.take() {
                if tokio::time::timeout(SHUTDOWN_DRAIN_TIMEOUT, &mut task)
                    .await
                    .is_err()
                {
                    task.abort();
                    let _ = task.await;
                }
            }
        }
    }
}

fn release_key(key: &Path) -> Option<ActiveHost> {
    let mut hosts = active_hosts().lock();
    let entry = hosts.get_mut(key)?;
    if entry.refs > 1 {
        entry.refs -= 1;
        return None;
    }
    let mut entry = hosts.remove(key)?;
    // Cancel and detach the listener while holding the lock so a replacement
    // start() for the same state_dir cannot overlap this dispatcher.
    entry.cancel.cancel();
    entry.dispatcher = None;
    Some(entry)
}

impl Drop for PushDispatcherLease {
    fn drop(&mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        if let Some(mut entry) = release_key(&key) {
            if let Some(task) = entry.task.take() {
                task.abort();
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn is_active_for(state_dir: &Path) -> bool {
    let key = normalized_state_dir(state_dir);
    active_hosts().lock().contains_key(&key)
}

#[cfg(test)]
pub(crate) fn active_snapshot_for(state_dir: &Path) -> Option<(usize, Arc<dyn Listener>)> {
    let key = normalized_state_dir(state_dir);
    active_hosts()
        .lock()
        .get(&key)
        .and_then(|entry| {
            entry
                .dispatcher
                .as_ref()
                .map(|dispatcher| (entry.refs, Arc::clone(dispatcher)))
        })
}
