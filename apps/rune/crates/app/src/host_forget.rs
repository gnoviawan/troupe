//! Forgetting a saved computer: the durable deletes the Remove dialog and the Connect
//! account share, and dropping the computers that left the account (#3460). React keeps the
//! same rules in `removeSavedHostData` and `troupe-connect/account-hosts.ts`.

use model::remote_access;
use model::remote_cache::LOCAL_HOST_ID;

use crate::{State, remote_hosts};

/// Name of the computer that left while it was on screen, kept across the page reload.
#[cfg(target_arch = "wasm32")]
const LEFT_WHILE_SHOWN_KEY: &str = "troupe.connect.leftWhileShown.v1";

/// Browser deletes that finished: the computer, and what to tell the user when one failed.
#[cfg(target_arch = "wasm32")]
pub(crate) type RemovalInbox =
    std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<(String, Result<(), String>)>>>;

impl State {
    /// Delete the cached chats (summaries and payload files), device credential, namespaced
    /// storage and push prefs of `host_id`, and its saved record last (React's
    /// `removeSavedHostData`), so a failed step leaves the computer to try again. The error
    /// is the Remove dialog's message.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn forget_host_data(&mut self, host_id: &str) -> Result<(), String> {
        const CHATS: &str = "Could not remove cached chats for this host. The host was kept so you can try again.";
        const CREDENTIAL: &str =
            "Could not remove the device credential for this host. The host was kept so you can try again.";
        const LOCAL_DATA: &str = "Could not clear local data for this host. The host was kept so you can try again.";
        const RECORD: &str = "Could not delete the saved host record. Try again.";
        fn step<E: std::fmt::Display>(
            host_id: &str,
            what: &str,
            message: &str,
            done: Result<(), E>,
        ) -> Result<(), String> {
            done.map_err(|err| {
                log::warn!("[host-switcher] failed to delete {what} for {host_id}: {err}");
                message.to_owned()
            })
        }

        step(host_id, "cached chats", CHATS, remote_hosts::try_delete_offline_host(host_id))?;
        step(host_id, "cached chat payloads", CHATS, self.push.chat_cache.delete_host(host_id))?;
        if let Some(device_auth) = &self.host_switcher.device_auth {
            step(host_id, "device credential", CREDENTIAL, device_auth.try_clear_host(host_id))?;
        }
        step(host_id, "credential storage", CREDENTIAL, remote_hosts::try_clear_host_credential_storage(host_id))?;
        let push = crate::push_storage::clear_host_push_prefs(&*self.push.store, host_id);
        step(host_id, "push preferences", LOCAL_DATA, push)?;
        let mut next_hosts = self.remote_hosts.clone();
        next_hosts.remove_host(host_id);
        step(host_id, "saved record", RECORD, remote_hosts::try_save(&next_hosts))?;

        self.remote_hosts = next_hosts;
        self.offline_chats.delete_host(host_id);
        Ok(())
    }

    /// The browser's [`Self::forget_host_data`]: `host_switcher_tick` hears the outcome.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn spawn_forget_host_data(&self, host_id: String) {
        let inbox = self.host_switcher.removal_inbox.clone();
        let waker = self.waker.clone();
        let push_store = std::sync::Arc::clone(&self.push.store);
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = async {
                remote_hosts::delete_offline_host_async(&host_id).await.map_err(|err| {
                    log::warn!("[host-switcher] failed to delete cached chats for {host_id}: {err}");
                    "Could not remove cached chats for this host. The host was kept so you can try again."
                        .to_owned()
                })?;
                client::browser_device::clear_async(&host_id).await.map_err(|err| {
                    log::warn!("[host-switcher] failed to clear device credential for {host_id}: {err}");
                    "Could not remove the device credential for this host. The host was kept so you can try again."
                        .to_owned()
                })?;
                remote_hosts::clear_host_namespaced_storage_strict(&host_id).map_err(|err| {
                    log::warn!("[host-switcher] failed to clear browser storage for {host_id}: {err}");
                    "Could not clear local browser storage for this host. The host was kept so you can try again."
                        .to_owned()
                })?;
                crate::push_storage::clear_host_push_prefs(&*push_store, &host_id).map_err(|err| {
                    log::warn!("[host-switcher] failed to clear push preferences for {host_id}: {err}");
                    "Could not clear local browser storage for this host. The host was kept so you can try again."
                        .to_owned()
                })?;
                remote_hosts::delete_host_async(&host_id).await.map_err(|err| {
                    log::warn!("[host-switcher] failed to delete saved host record for {host_id}: {err}");
                    "Could not delete the saved host record. Try again.".to_owned()
                })
            }
            .await;
            inbox.borrow_mut().push_back((host_id, outcome));
            if let Some(wake) = waker {
                wake();
            }
        });
    }

    /// One finished browser delete: the Remove dialog's, or one the account asked for.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn host_data_forgotten(&mut self, host_id: &str, outcome: Result<(), String>) {
        let left = self.host_switcher.forgetting.remove(host_id);
        if let Err(message) = outcome {
            // An account read tries again by itself, and only the dialog's own computer
            // may put an error in it.
            if self.host_switcher.pending_remove.as_ref().is_some_and(|h| h.id == host_id) {
                self.host_switcher.removing = false;
                self.host_switcher.remove_error = Some(message);
            }
            return;
        }
        if let Some(device_auth) = &self.host_switcher.device_auth {
            device_auth.clear_host_memory(host_id);
        }
        self.offline_chats.delete_host(host_id);
        self.remote_hosts.remove_host(host_id);
        match left {
            Some(name) => self.host_left_account(host_id, &name),
            None => self.finish_host_removal(host_id),
        }
    }

    /// After a fleet read that landed: forget the saved computers that came from this Connect
    /// server and are no longer in the account. Call it last: a computer on screen gives way
    /// to this one, which swaps the state behind `self`.
    pub(crate) fn forget_hosts_off_account(&mut self) {
        let Some(session) = &self.troupe_connect.model.session else { return };
        let mut listed: std::collections::HashSet<String> =
            self.troupe_connect.model.fleet_hosts.iter().map(|h| h.host_id.clone()).collect();
        listed.extend(self.this_desktop_host_id());
        let left = self.remote_hosts.hosts_off_account(&session.connect_url, &listed);
        for host in left {
            #[cfg(not(target_arch = "wasm32"))]
            if self.forget_host_data(&host.id).is_ok() {
                self.host_left_account(&host.id, &host.display_name);
            }
            #[cfg(target_arch = "wasm32")]
            {
                let removing = self.host_switcher.removing
                    && self.host_switcher.pending_remove.as_ref().is_some_and(|h| h.id == host.id);
                if !removing && !self.host_switcher.forgetting.contains_key(&host.id) {
                    self.host_switcher.forgetting.insert(host.id.clone(), host.display_name);
                    self.spawn_forget_host_data(host.id);
                }
            }
        }
    }

    /// The local data of a computer that left the account is gone: drop its link, leave it if
    /// it is on screen, and say so once.
    fn host_left_account(&mut self, host_id: &str, name: &str) {
        log::info!("[host-switcher] forgot {host_id}: it left the Connect account");
        #[cfg(target_arch = "wasm32")]
        if host_id == self.host_switcher.active_host_id {
            // Leaving it reloads the page, so the message waits for the next boot.
            if let Err(err) = self.push.store.set_item(LEFT_WHILE_SHOWN_KEY, name) {
                log::warn!("[host-switcher] could not keep the removed computer's name: {err}");
            }
            self.settle_host_removal(host_id, LOCAL_HOST_ID);
            return;
        }
        self.settle_host_removal(host_id, LOCAL_HOST_ID);
        // After the switch: toasts belong to the computer on screen.
        self.announce_host_left(name);
    }

    fn announce_host_left(&mut self, name: &str) {
        let text = remote_access::fill("computers.left", &[("name", name)]);
        self.toasts.push(self.now, ui::overlay::ToastKind::Info, text, None);
    }

    /// After the reload that left a removed computer: say why the page changed.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn announce_host_left_while_shown(&mut self) {
        let Some(name) = self.push.store.get_item(LEFT_WHILE_SHOWN_KEY) else { return };
        if let Err(err) = self.push.store.remove_item(LEFT_WHILE_SHOWN_KEY) {
            log::warn!("[host-switcher] could not clear the removed computer's name: {err}");
        }
        self.announce_host_left(&name);
    }
}
