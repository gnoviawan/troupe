//! Durable saved-host writes for the host switcher (React `HostSwitcher.tsx`
//! `renameHost`/`setArchived`): the store write completes before the mutation
//! is adopted, so a durable failure surfaces the action's React error string
//! and the saved record keeps its old value.

use model::remote::{SavedHost, SavedHosts};

use crate::{State, remote_hosts};

/// Which host-row action an in-flight durable write belongs to (React's
/// `renameHost` vs `setArchived` calls on the saved-host store).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostWriteKind {
    Rename,
    Archive,
}

impl HostWriteKind {
    pub(crate) fn log_name(self) -> &'static str {
        match self {
            Self::Rename => "rename",
            Self::Archive => "archive",
        }
    }
}

/// A durable saved-host write completed by the IndexedDB bridge. The mutation
/// is re-applied to live state only after the write lands, like React awaiting
/// `backend.put(host)` before reporting success.
#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
pub(crate) enum HostWriteOutcome {
    Saved {
        kind: HostWriteKind,
        host: SavedHost,
    },
    Failed {
        kind: HostWriteKind,
    },
}

impl State {
    /// Persist the prepared saved-host snapshot before adopting it, matching
    /// React's `await backend.put(host)` ordering: a durable failure surfaces
    /// the action's error string and leaves the saved record unchanged.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn persist_host_write(
        &mut self,
        kind: HostWriteKind,
        host_id: String,
        pending: SavedHosts,
        updated: SavedHost,
    ) {
        match remote_hosts::try_save(&pending) {
            Ok(()) => self.adopt_host_write(kind, &host_id, &updated),
            Err(err) => {
                log::warn!(
                    "[host-switcher] failed to persist {} for {host_id}: {err}",
                    kind.log_name()
                );
                self.set_host_write_error(kind);
            }
        }
    }

    /// Await the durable IndexedDB write, then let the tick adopt the mutation.
    /// The row keeps its old value until the store confirms the write, so a
    /// failed write can never look saved.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn persist_host_write(
        &mut self,
        kind: HostWriteKind,
        host_id: String,
        _pending: SavedHosts,
        updated: SavedHost,
    ) {
        let inbox = std::rc::Rc::clone(&self.host_switcher.write_inbox);
        let waker = self.waker.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = match remote_hosts::save_host_async(&updated).await {
                Ok(()) => HostWriteOutcome::Saved {
                    kind,
                    host: updated,
                },
                Err(err) => {
                    log::warn!(
                        "[host-switcher] failed to persist {} for {host_id}: {err}",
                        kind.log_name()
                    );
                    HostWriteOutcome::Failed { kind }
                }
            };
            inbox.borrow_mut().push_back(outcome);
            if let Some(wake) = waker {
                wake();
            }
        });
    }

    /// Re-apply a durably persisted mutation to live state, mirror it onto the
    /// active host record, and clear the action's error state. Re-applying by
    /// value keeps concurrent rename/archive writes from clobbering each other.
    pub(crate) fn adopt_host_write(
        &mut self,
        kind: HostWriteKind,
        host_id: &str,
        persisted: &SavedHost,
    ) {
        let now = self.host_switcher_now_ms();
        match kind {
            HostWriteKind::Rename => {
                let _ = self
                    .remote_hosts
                    .rename_host(host_id, &persisted.display_name, now);
                self.host_switcher.renaming_id = None;
                self.host_switcher.rename_error = None;
                log::info!("[host-switcher] renamed saved host {host_id}");
            }
            HostWriteKind::Archive => {
                let _ = self
                    .remote_hosts
                    .set_archived(host_id, persisted.archived, now);
                self.host_switcher.action_error = None;
                log::info!(
                    "[host-switcher] {} host {host_id} (local only)",
                    if persisted.archived {
                        "archived"
                    } else {
                        "unarchived"
                    }
                );
            }
        }
        if self.session.remote_host.as_ref().is_some_and(|h| h.id == host_id) {
            self.session.remote_host = self.remote_hosts.get(host_id, now);
        }
        // A concurrent save of the pre-mutation record (a route merge or a
        // reconnect upsert) can still be queued behind this durable write on
        // web, where the bridge serializes puts; when adoption left the live
        // record ahead of the saved one, persist it again so the newest record
        // lands last. On desktop the whole-map `try_save` already covered it.
        if let Some(live) = self.remote_hosts.get(host_id, now)
            && live != *persisted
        {
            remote_hosts::save_host(&self.remote_hosts, &live);
        }
    }

    fn set_host_write_error(&mut self, kind: HostWriteKind) {
        match kind {
            HostWriteKind::Rename => {
                self.host_switcher.rename_error = Some("Could not rename this host.".to_owned());
            }
            HostWriteKind::Archive => {
                self.host_switcher.action_error =
                    Some("Could not update archive state for this host.".to_owned());
            }
        }
    }

    /// Drain completed durable writes from `write_inbox`; returns true when any
    /// were processed. Called from `host_switcher_tick`.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn drain_host_writes(&mut self) -> bool {
        let writes: Vec<HostWriteOutcome> = self
            .host_switcher
            .write_inbox
            .borrow_mut()
            .drain(..)
            .collect();
        if writes.is_empty() {
            return false;
        }
        for write in writes {
            match write {
                HostWriteOutcome::Saved { kind, host } => {
                    let host_id = host.id.clone();
                    self.adopt_host_write(kind, &host_id, &host);
                }
                HostWriteOutcome::Failed { kind } => self.set_host_write_error(kind),
            }
        }
        true
    }
}
