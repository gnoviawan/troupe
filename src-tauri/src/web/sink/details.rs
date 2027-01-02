//! Where the relay keeps chat details ([`crate::web::chat_details`]) up to
//! date and tells the `chat_details` watchers: a change of what a chat asks at
//! once, every other change at most once a second for each chat, the newest
//! wins.
//!
//! Lock order: the view of the details is taken after the watch hub (whose
//! state closure reads it) and before the activity table, the ticket tables and
//! the persisted session catalog it reads. Nothing here holds the view while
//! calling into the hub.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use troupe_protocol::ws::{ChatAskKind, ChatDetails};

use crate::web::chat_details::{ChatDetailsTable, DetailInputs, Touch};
use crate::web::watch::{publish_chat_details, WatchKind};

use super::WsRelaySink;

/// The shortest time between two rounds of changes.
const PACE: Duration = Duration::from_secs(1);

/// The task that sends the marked changes. It starts with the first watcher
/// and sleeps while nothing is marked.
#[derive(Default)]
pub(super) struct DetailsPacer {
    marked: Arc<Notify>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl WsRelaySink {
    /// The details of every agent chat.
    #[must_use]
    pub fn chat_details(&self) -> &ChatDetailsTable {
        &self.chat_details
    }

    /// An event of `sid` was folded into its facts. Call after
    /// `observe_activity`, whose `busy` the details read, and outside the
    /// locks of the publish.
    pub(super) fn announce_details(&self, sid: &str, touch: Touch) {
        match touch {
            Touch::Nothing => {}
            Touch::Soon => {
                if self.details_watched() {
                    self.chat_details.mark(sid);
                    self.details_pacer.marked.notify_one();
                }
            }
            Touch::Now => self.refresh_chat_details(sid),
        }
    }

    /// What `sid` asks may have changed (a request was raised, answered or
    /// released), or whether it works.
    pub(super) fn refresh_chat_details(&self, sid: &str) {
        if !self.details_watched() {
            return;
        }
        match self.chat_details.look(sid, || self.detail_inputs(sid)) {
            Touch::Nothing => {}
            Touch::Soon => self.details_pacer.marked.notify_one(),
            Touch::Now => {
                tracing::debug!(
                    session = %crate::logging::redact_session_id(sid),
                    "what the chat asks changed"
                );
                publish_chat_details(self, sid);
            }
        }
    }

    /// The session was deleted: drop its facts and tell the watchers.
    pub(super) fn forget_details(&self, sid: &str) {
        self.chat_details.forget(sid);
        self.refresh_chat_details(sid);
    }

    /// The state for a new `chat_details` watcher.
    pub(crate) fn watch_chat_details(&self) -> BTreeMap<String, ChatDetails> {
        self.chat_details.watch(
            || self.chat_activity.needing_you(),
            |sid| self.detail_inputs(sid),
        )
    }

    /// Make sure the marked changes of `relay` are sent. Call from a runtime,
    /// before each new watcher.
    pub(crate) fn pace_chat_details(relay: &Arc<Self>) {
        let mut task = relay.details_pacer.task.lock();
        if task.as_ref().is_some_and(|task| !task.is_finished()) {
            return;
        }
        let marked = Arc::clone(&relay.details_pacer.marked);
        let relay = Arc::downgrade(relay);
        *task = Some(tokio::spawn(async move {
            loop {
                marked.notified().await;
                let Some(relay) = relay.upgrade() else {
                    return;
                };
                let changed = relay.chat_details.settle(|sid| relay.detail_inputs(sid));
                for sid in &changed {
                    publish_chat_details(&relay, sid);
                }
                drop(relay);
                if !changed.is_empty() {
                    tokio::time::sleep(PACE).await;
                }
            }
        }));
    }

    /// Whether someone watches the details. The last watcher leaves without a
    /// word, so the first change after that drops the view.
    fn details_watched(&self) -> bool {
        let Some(generation) = self.chat_details.watched() else {
            return false;
        };
        self.watches.subscriber_count(WatchKind::ChatDetails, "") > 0
            || !self.chat_details.unwatch(generation)
    }

    fn detail_inputs(&self, sid: &str) -> DetailInputs {
        let permissions = self
            .rendezvous()
            .map(|tickets| tickets.waiting(sid))
            .unwrap_or_default();
        let folder = (!permissions.is_empty())
            .then(|| self.chat_folder(sid))
            .flatten();
        let questions = self
            .question_rendezvous()
            .map(|tickets| tickets.waiting(sid));
        let kinds = [
            (ChatAskKind::Permission, permissions),
            (ChatAskKind::Question, questions.unwrap_or_default()),
            (ChatAskKind::Form, self.elicitations.blocking(sid)),
            (ChatAskKind::Install, self.mcp_installs.waiting(sid)),
        ];
        DetailInputs {
            busy: self.chat_activity.get(sid).busy,
            waiting: kinds
                .into_iter()
                .flat_map(|(kind, waiting)| {
                    waiting
                        .into_iter()
                        .map(move |(since, request)| (kind, since, request))
                })
                .collect(),
            folder,
        }
    }

    /// The folder the agent of `sid` was started in, from its saved record.
    fn chat_folder(&self, sid: &str) -> Option<String> {
        let metadata = self.persistence.as_ref()?.metadata(sid).ok()?;
        Some(metadata.worktree_path.unwrap_or(metadata.cwd))
    }
}

impl Drop for DetailsPacer {
    fn drop(&mut self) {
        if let Some(task) = self.task.get_mut().take() {
            task.abort();
        }
    }
}
