//! Standing Order 34: one Web Push host per browser origin at a time.
//!
//! Same-VAPID-key hosts share the browser's `PushSubscription` without confirmation.
//! A different-VAPID-key host requests an explicit "Move push here" confirmation before
//! replacing the browser subscription and marks prior host records superseded (their
//! remote hosts prune the revoked endpoint on 410 Gone).

use crate::State;
use crate::push_platform::bridge;
use crate::push_state::{
    ActiveSubscription, PUSH_MOVE_CONFIRM, PermissionState, PushBusy, PushHostRef, PushMoveConfirm,
};
use crate::push_storage::{self, OtherEndpointOwners, StoredPushSubscription};

const MAX_EXISTING_LOOKUP_RETRIES: u8 = 1;

/// True iff the live browser subscription uses the same VAPID public key as `new_public_key`.
/// Mirrors React `browserSubMatchesKey` in `src/renderer/lib/push.ts`.
pub(crate) fn browser_sub_matches_key(
    active: &ActiveSubscription,
    new_public_key: &str,
    other_owners: &OtherEndpointOwners,
    self_stored: Option<&StoredPushSubscription>,
) -> bool {
    let normalized_new = push_storage::normalize_b64url(new_public_key);
    if let Some(browser_key) = active.application_server_key.as_deref().filter(|k| !k.is_empty()) {
        return push_storage::normalize_b64url(browser_key) == normalized_new;
    }
    // Browser hid `options.applicationServerKey`: treat as same-key only when every active
    // local owner explicitly recorded the matching VAPID public key.
    if other_owners.has_unattributed_legacy {
        return false;
    }
    let mut owners: Vec<&StoredPushSubscription> = other_owners.owners.iter().collect();
    if let Some(record) = self_stored
        && record.superseded_by_host_id.is_none()
        && record.endpoint == active.subscription.endpoint
    {
        owners.push(record);
    }
    if owners.is_empty() {
        return false;
    }
    owners.iter().all(|owner| {
        owner
            .public_key
            .as_deref()
            .filter(|k| !k.is_empty())
            .is_some_and(|k| push_storage::normalize_b64url(k) == normalized_new)
    })
}

impl State {
    pub(crate) fn resolve_host_display_name(
        &self,
        host_id: &str,
        fallback_name: Option<&str>,
    ) -> String {
        if let Some(current) = self.session.remote_host.as_ref()
            && current.id == host_id
            && !current.display_name.trim().is_empty()
        {
            return current.display_name.trim().to_owned();
        }
        let now_ms = crate::ids::now_ms() as u64;
        if let Some(saved) = self.remote_hosts.get(host_id, now_ms)
            && !saved.display_name.trim().is_empty()
        {
            return saved.display_name.trim().to_owned();
        }
        fallback_name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(host_id)
            .to_owned()
    }

    pub(crate) fn resolve_other_active_host_ref(
        &self,
        host_id: &str,
        endpoint: &str,
    ) -> Option<PushHostRef> {
        let found = push_storage::find_other_active_endpoint_owners(
            self.push.store.as_ref(),
            host_id,
            endpoint,
        );
        if !found.owners.is_empty() {
            let names: Vec<String> = found
                .owners
                .iter()
                .map(|o| self.resolve_host_display_name(&o.host_id, o.host_name.as_deref()))
                .collect();
            let host_name = match names.as_slice() {
                [only] => only.clone(),
                [first, second] => format!("{first} and {second}"),
                [first, second, rest @ ..] => {
                    let n = rest.len();
                    let noun = if n == 1 { "other host" } else { "other hosts" };
                    format!("{first}, {second}, and {n} {noun}")
                }
                [] => unreachable!(),
            };
            return Some(PushHostRef {
                host_id: found.owners[0].host_id.clone(),
                host_name,
            });
        }
        if found.has_unattributed_legacy {
            return Some(PushHostRef {
                host_id: String::new(),
                host_name: "another host".into(),
            });
        }
        None
    }

    /// Update `active_other_host` from the live browser endpoint and local per-host records.
    pub(crate) fn refresh_other_host_status(&mut self) {
        let Some(host_id) = self.current_host_id() else {
            self.push.active_other_host = None;
            return;
        };
        if self.push.subscription_id.is_some() {
            self.push.active_other_host = None;
            return;
        }
        self.push.active_other_host = self
            .push
            .active_subscription
            .as_ref()
            .and_then(|active| self.resolve_other_active_host_ref(&host_id, &active.subscription.endpoint));
    }

    /// Check whether subscribing with `vapid_key` would replace another host's different-key
    /// browser subscription. Returns `true` if a confirmation dialog was opened instead.
    pub(crate) fn maybe_prompt_move_push(&mut self, vapid_key: &str) -> bool {
        if self.push.replace_other_host_endpoint.is_some() {
            return false;
        }
        let (Some(host_id), Some(active)) =
            (self.current_host_id(), self.push.active_subscription.clone())
        else {
            return false;
        };
        let other_owners = push_storage::find_other_active_endpoint_owners(
            self.push.store.as_ref(),
            &host_id,
            &active.subscription.endpoint,
        );
        let self_stored = push_storage::read_subscription_for_host(self.push.store.as_ref(), &host_id);
        if browser_sub_matches_key(&active, vapid_key, &other_owners, self_stored.as_ref()) {
            return false;
        }
        let Some(other_host) =
            self.resolve_other_active_host_ref(&host_id, &active.subscription.endpoint)
        else {
            return false;
        };
        self.open_move_push_confirm(other_host, vapid_key.to_owned(), active.subscription.endpoint);
        true
    }

    pub(crate) fn open_move_push_confirm(
        &mut self,
        other_host: PushHostRef,
        vapid_key: String,
        old_endpoint: String,
    ) {
        self.push.busy = PushBusy::Idle;
        self.push.pending_vapid_key = None;
        self.push.active_other_host = Some(other_host.clone());
        if self.settings_window() != Some(crate::settings_view::Window::App) {
            // Preferences closed before the async reply arrived; do not push an invisible overlay.
            self.push.pending_move_confirm = None;
            return;
        }
        log::info!("[push] browser push owned by another host with different VAPID key; confirming move");
        self.push.pending_move_confirm =
            Some(PushMoveConfirm { other_host, vapid_key, old_endpoint });
        self.overlays.open(PUSH_MOVE_CONFIRM);
    }

    /// Close any move-confirmation dialog and abort an unconfirmed subscribe kickoff when
    /// Preferences closes so no invisible overlay can remain on the Back stack.
    pub(crate) fn push_close_settings(&mut self) {
        self.push.pending_move_confirm = None;
        self.push.replace_other_host_endpoint = None;
        self.push.pending_vapid_key = None;
        if self.push.busy == PushBusy::Subscribing && self.push.subscribe_in_flight.is_none() {
            self.push.generation = self.push.generation.wrapping_add(1);
            self.push.busy = PushBusy::Idle;
        }
        self.close(PUSH_MOVE_CONFIRM);
    }

    /// Load ONLY `host_id`'s stored push record and desired privacy preference.
    /// Restored web preferences are never marked host-confirmed and are NEVER automatically
    /// replayed over the host, preventing stale localStorage data from downgrading host privacy.
    pub(crate) fn sync_push_state_for_host(&mut self, host_id: &str) {
        self.push.last_synced_host_id = Some(host_id.to_owned());
        let desired =
            push_storage::load_hide_content_for_host(self.push.store.as_ref(), Some(host_id))
                .unwrap_or(true);
        let stored = push_storage::read_subscription_for_host(self.push.store.as_ref(), host_id);
        self.push.hide_content = desired;
        match stored {
            Some(record) if record.superseded_by_host_id.is_some() => {
                let by_id = record.superseded_by_host_id.unwrap_or_default();
                let by_name = self.resolve_host_display_name(
                    &by_id,
                    record.superseded_by_host_name.as_deref(),
                );
                self.push.subscription_id = None;
                self.push.subscription_endpoint = None;
                self.push.confirmed_hide_content = None;
                self.push.hide_content_sync_needed = false;
                self.push.superseded_by = Some(PushHostRef { host_id: by_id, host_name: by_name });
            }
            Some(record) => {
                self.push.superseded_by = None;
                let endpoint_mismatch = self
                    .push
                    .active_subscription
                    .as_ref()
                    .is_some_and(|active| active.subscription.endpoint != record.endpoint);
                if endpoint_mismatch {
                    self.push.subscription_id = None;
                    self.push.subscription_endpoint = None;
                    self.push.confirmed_hide_content = None;
                    self.push.hide_content_sync_needed = false;
                } else {
                    let same_sub = self.push.subscription_id.as_deref()
                        == Some(record.id.as_str())
                        && self.push.subscription_endpoint.as_deref()
                            == Some(record.endpoint.as_str());
                    self.push.subscription_id = Some(record.id);
                    self.push.subscription_endpoint = Some(record.endpoint);
                    if !same_sub || self.push.confirmed_hide_content != Some(desired) {
                        self.push.confirmed_hide_content = None;
                        self.push.hide_content_sync_needed = false;
                    }
                }
            }
            None => {
                self.push.superseded_by = None;
                self.push.subscription_id = None;
                self.push.subscription_endpoint = None;
                self.push.confirmed_hide_content = None;
                self.push.hide_content_sync_needed = false;
            }
        }
        self.refresh_other_host_status();
    }

    pub(crate) fn push_existing_discovered(
        &mut self,
        result: Result<Option<ActiveSubscription>, String>,
    ) {
        match result {
            Ok(Some(active)) => {
                self.push.existing_lookup_failed = false;
                self.push.existing_lookup_retries = 0;
                if self.push.busy == PushBusy::Unsubscribing {
                    return;
                }
                let endpoint_mismatch = self
                    .push
                    .subscription_endpoint
                    .as_deref()
                    .is_some_and(|ep| ep != active.subscription.endpoint);
                self.push.active_subscription = Some(active);
                if endpoint_mismatch {
                    // The browser endpoint belongs to another subscription/host; do not treat
                    // this host's stale record as active or delete any other host's record.
                    self.push.subscription_id = None;
                    self.push.subscription_endpoint = None;
                    self.push.confirmed_hide_content = None;
                    self.push.hide_content_sync_needed = false;
                } else {
                    self.maybe_flush_hide_content_sync();
                }
                self.refresh_other_host_status();
            }
            Ok(None) => {
                self.push.existing_lookup_failed = false;
                self.push.existing_lookup_retries = 0;
                if self.push.busy == PushBusy::Idle && self.push.subscribe_in_flight.is_none() {
                    self.push.active_subscription = None;
                    self.push.active_other_host = None;
                    self.push.subscription_id = None;
                    self.push.subscription_endpoint = None;
                    self.push.confirmed_hide_content = None;
                    self.push.hide_content_sync_needed = false;
                    if let Some(host_id) = self.current_host_id()
                        && push_storage::read_subscription_for_host(
                            self.push.store.as_ref(),
                            &host_id,
                        )
                        .is_some_and(|r| r.superseded_by_host_id.is_none())
                    {
                        let _ = push_storage::clear_subscription_for_host(
                            self.push.store.as_ref(),
                            &host_id,
                        );
                    }
                }
            }
            Err(message) => {
                log::warn!("[push] existing subscription lookup failed: {message}");
                self.push.existing_lookup_failed = true;
                if self.push.existing_lookup_retries < MAX_EXISTING_LOOKUP_RETRIES
                    && self.push.env.permission == PermissionState::Granted
                {
                    self.push.existing_lookup_retries += 1;
                    bridge::check_existing(self.push.inbox.clone(), self.waker.clone());
                } else if self.push.hide_content_sync_needed {
                    self.revert_unapplied_hide_content(format!(
                        "Could not update notification privacy on the host: {message}"
                    ));
                }
            }
        }
    }

    /// User clicked "Move push here" in the confirmation dialog.
    pub fn push_confirm_move(&mut self) {
        let Some(confirm) = self.push.pending_move_confirm.take() else {
            self.close(PUSH_MOVE_CONFIRM);
            return;
        };
        self.close(PUSH_MOVE_CONFIRM);
        self.push.error = None;
        self.push.busy = PushBusy::Subscribing;
        self.push.replace_other_host_endpoint = Some(confirm.old_endpoint);
        self.push.pending_vapid_key = Some(confirm.vapid_key);
        self.maybe_start_browser_subscribe();
    }

    /// User cancelled moving push notifications from another host.
    pub fn push_cancel_move(&mut self) {
        self.push.pending_move_confirm = None;
        self.push.replace_other_host_endpoint = None;
        self.push.pending_vapid_key = None;
        self.close(PUSH_MOVE_CONFIRM);
    }

    /// Mark any other active local host records on `old_endpoint` superseded after replacing
    /// the browser subscription.
    pub(crate) fn mark_moved_push_superseded(&mut self, old_endpoint: &str) {
        let Some(host_id) = self.current_host_id() else {
            return;
        };
        let host_name = self.resolve_host_display_name(&host_id, None);
        match push_storage::mark_endpoint_owners_superseded(
            self.push.store.as_ref(),
            &host_id,
            &host_name,
            old_endpoint,
        ) {
            Ok(superseded) => {
                log::info!(
                    "[push] moved browser push subscription to host; superseded {} prior host record(s)",
                    superseded.len()
                );
            }
            Err(err) => {
                log::warn!("[push] could not mark prior push host record superseded: {err}");
            }
        }
    }
}
