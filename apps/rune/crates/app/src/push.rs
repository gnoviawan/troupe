//! Web Push (web) and privacy-safe native notifications (desktop).
//!
//! On the web, `crates/web/index.html` exposes `globalThis.TROUPE_PUSH`, which reuses the root
//! service worker (`/sw.js`, scope `/`). Passive detection never prompts; permission requests and
//! `PushManager.subscribe` run only on an explicit user gesture.
//! Subscriptions are stored per authenticated `hostId` (`push_storage.rs`), and while subscribed
//! on web the UI displays only the `hideContent` value explicitly confirmed by the host.
//! Native desktop builds never pretend `PushManager` exists: they route live chat events through
//! the existing platform notifier (`notify.rs`) with the same `hideContent` privacy rule.

use serde_json::{Value, json};
use troupe_protocol::ws::{
    PushConfigReply, PushSubscribePayload, PushSubscribeReply, PushSubscription,
    PushUnsubscribePayload, WsError, WsRequestType,
};

pub use crate::push_deep_link::{
    DEEP_LINK_FALLBACK_TIMEOUT_SECS, DeepLinkOutcome, PendingDeepLink,
    build_saved_host_deep_link_url, pick_saved_host_route_url,
};
use crate::push_platform::{bridge, drain_inbox};
pub use crate::push_platform::{
    DeepLink, RUNE_DEEP_LINK_PATH, ValidatedPush, build_deep_link, parse_deep_link,
    parse_push_payload,
};
pub use crate::push_state::{
    ActiveSubscription, DESCRIPTION_HIDE_CONTENT, DeviceApproval, HIDDEN_BODY_FINISHED,
    HIDDEN_BODY_NEEDS_YOU, HIDDEN_TITLE, LABEL_HIDE_CONTENT, LABEL_TOGGLE, MSG_DENIED,
    MSG_INSECURE, MSG_IOS_NOT_INSTALLED, MSG_NOT_APPROVED, MSG_POLICY_OFF, MSG_REJECTED,
    MSG_REVOKED, MSG_UNSUPPORTED, PUSH_MOVE_CONFIRM, PermissionState, PushBusy, PushEnvironment,
    PushHostRef, PushStatus, PushUi, chat_notice, move_push_confirm_message,
    other_host_push_message, superseded_push_message,
};
pub(crate) use crate::push_state::{
    BridgeEvent, SubscribeKind, SubscribeOp, device_approval_from_error,
    is_definite_prewrite_rejection,
};
use crate::push_storage::{self, StoredPushSubscription};
use crate::sync::Pending;
use crate::State;

impl State {
    pub fn push_status(&self) -> PushStatus {
        self.push.status(self.first_run.remote_policy.as_deref())
    }

    /// The native app's notification preference, kept once for the window.
    pub(crate) fn push_load_native_prefs(&mut self) {
        if let Some(hide) = push_storage::load_hide_content_for_host(self.push.store.as_ref(), None) {
            self.push.hide_content = hide;
        }
    }

    pub(crate) fn current_host_id(&self) -> Option<String> {
        self.session.remote_host.as_ref().map(|h| h.id.clone())
    }

    pub(crate) fn push_start(&mut self, search: &str) {
        if !self.push.env.is_web {
            self.push_load_native_prefs();
        } else {
            bridge::subscribe_navigate(self.push.inbox.clone(), self.waker.clone());
        }
        self.push_refresh_env();
        self.push_deep_link_start(search);
    }

    /// Passive environment check: reads browser capabilities, reloads host-scoped preferences
    /// when idle (never marking them host-confirmed), and inspects existing browser subscription
    /// without ever prompting for notification permission.
    pub(crate) fn push_refresh_env(&mut self) {
        if let Some(env) = bridge::detect() {
            self.push.env = env;
            if self.push.busy == PushBusy::Idle
                && self.push.subscribe_in_flight.is_none()
                && !self.push.hide_content_sync_needed
                && self.push.error.is_none()
                && let Some(host_id) = self.current_host_id()
            {
                self.sync_push_state_for_host(&host_id);
            }
            if self.push.env.permission == PermissionState::Granted {
                self.push.existing_lookup_failed = false;
                self.push.existing_lookup_retries = 0;
                bridge::check_existing(self.push.inbox.clone(), self.waker.clone());
            }
        }
    }

    pub(crate) fn push_device_waiting(&mut self) {
        log::info!("[push] device approval pending; push controls disabled");
        self.push.approval = DeviceApproval::Pending;
    }

    pub(crate) fn push_authenticated(&mut self, reply: &client::ws::AuthenticatedReply) {
        self.push.approval = if reply.host.is_some() {
            DeviceApproval::Approved
        } else {
            DeviceApproval::NotADevice
        };
        if let Some(host) = reply.host.as_ref() {
            if let Err(err) = push_storage::save_last_host_id(self.push.store.as_ref(), &host.id) {
                log::warn!("[push] could not remember last authenticated host id: {err}");
            }
            if self.push.env.is_web {
                let same_host = self.push.last_synced_host_id.as_deref() == Some(host.id.as_str());
                let has_pending_user_op = self.push.subscribe_in_flight.is_some()
                    || self.push.hide_content_sync_needed
                    || self.push.busy != PushBusy::Idle;
                if same_host && has_pending_user_op {
                    // Preserve in-flight or queued user privacy/subscription operations across
                    // same-host reconnect so reauthentication never overwrites a pending choice.
                } else {
                    if !same_host {
                        self.push.generation = self.push.generation.wrapping_add(1);
                        self.push.busy = PushBusy::Idle;
                        self.push.subscribe_in_flight = None;
                        self.push.unsubscribe_pending = false;
                        self.push.hide_content_sync_needed = false;
                        self.push.error = None;
                    }
                    self.sync_push_state_for_host(&host.id);
                }
            }
        } else if self.push.env.is_web {
            self.push.last_synced_host_id = None;
            self.push.subscription_id = None;
            self.push.subscription_endpoint = None;
            self.push.confirmed_hide_content = None;
            self.push.hide_content_sync_needed = false;
        }
        if self.push.existing_lookup_failed && self.push.env.permission == PermissionState::Granted
        {
            self.push.existing_lookup_failed = false;
            self.push.existing_lookup_retries = 0;
            bridge::check_existing(self.push.inbox.clone(), self.waker.clone());
        }
        self.maybe_flush_hide_content_sync();
        self.resolve_deep_link();
    }

    /// User-gesture handler for the "Push notifications on this device" toggle.
    pub fn push_toggle(&mut self) {
        match self.push_status() {
            PushStatus::Off => {
                log::info!("[push] user requested push subscription");
                self.push.generation = self.push.generation.wrapping_add(1);
                let generation = self.push.generation;
                self.push.error = None;
                self.push.busy = PushBusy::Subscribing;
                self.push.unsubscribe_pending = false;
                self.push.pending_vapid_key = None;
                if self.push.env.permission == PermissionState::Default {
                    self.push.permission_pending =
                        bridge::request_permission(self.push.inbox.clone(), self.waker.clone());
                } else {
                    self.push.permission_pending = false;
                }
                self.call(WsRequestType::PushConfig, json!({}), Pending::PushConfig(generation));
            }
            PushStatus::On => {
                log::info!("[push] user requested push unsubscribe");
                self.push.generation = self.push.generation.wrapping_add(1);
                self.push.error = None;
                self.push.busy = PushBusy::Unsubscribing;
                self.push.hide_content_sync_needed = false;
                if self.push.subscribe_in_flight.is_some() {
                    self.push.unsubscribe_pending = true;
                } else {
                    self.send_push_unsubscribe();
                }
            }
            _ => {}
        }
    }

    fn send_push_unsubscribe(&mut self) {
        self.push.unsubscribe_pending = false;
        let generation = self.push.generation;
        if let Some(id) = self.push.subscription_id.clone() {
            let payload = serde_json::to_value(PushUnsubscribePayload { id })
                .expect("PushUnsubscribePayload serializes");
            self.command(
                WsRequestType::PushUnsubscribe,
                payload,
                Pending::PushUnsubscribe(generation),
            );
        } else {
            self.finish_browser_unsubscribe();
        }
    }

    pub(crate) fn push_config_replied(
        &mut self,
        generation: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        if generation != self.push.generation || self.push.busy != PushBusy::Subscribing {
            return;
        }
        let reply = match result {
            Ok(Some(value)) => serde_json::from_value::<PushConfigReply>(value)
                .map_err(|_| "Unreadable push configuration from host".to_owned()),
            Ok(None) => Err("Host returned empty push configuration".to_owned()),
            Err(error) => {
                if let Some(approval) = device_approval_from_error(&error.code) {
                    self.push.approval = approval;
                }
                Err(error.message)
            }
        };
        let config = match reply {
            Ok(config) => config,
            Err(message) => {
                log::warn!("[push] push.config failed: {message}");
                self.push.busy = PushBusy::Idle;
                self.push.permission_pending = false;
                self.push.pending_vapid_key = None;
                self.push.error = Some(message);
                return;
            }
        };
        self.push.pending_vapid_key = Some(config.public_key);
        self.maybe_start_browser_subscribe();
    }

    pub(crate) fn maybe_start_browser_subscribe(&mut self) {
        if self.push.busy != PushBusy::Subscribing || self.push.permission_pending {
            return;
        }
        if self.push.env.permission == PermissionState::Denied {
            self.push.busy = PushBusy::Idle;
            self.push.pending_vapid_key = None;
            return;
        }
        let Some(vapid_key) = self.push.pending_vapid_key.clone() else {
            return;
        };
        let normalized_key = push_storage::normalize_b64url(&vapid_key);
        self.push.pending_public_key = Some(normalized_key);
        if self.maybe_prompt_move_push(&vapid_key) {
            return;
        }
        let replace_expected = self.push.replace_other_host_endpoint.clone();
        self.push.pending_vapid_key = None;
        if !bridge::subscribe(
            &vapid_key,
            replace_expected.as_deref(),
            self.push.inbox.clone(),
            self.waker.clone(),
        ) {
            log::warn!("[push] browser push subscribe kickoff failed; bridge unavailable");
            self.push.busy = PushBusy::Idle;
            self.push.replace_other_host_endpoint = None;
            self.push.error = Some(
                "Could not start browser push subscription. Reload the page and try again.".into(),
            );
        }
    }

    /// Complete the browser-subscription step and register the subscription with the host.
    pub fn push_browser_subscribed(&mut self, subscription: PushSubscription, origin: String) {
        let key = self.push.pending_public_key.clone();
        self.push_browser_subscribed_with_key(subscription, origin, key);
    }

    fn push_browser_subscribed_with_key(
        &mut self,
        subscription: PushSubscription,
        origin: String,
        application_server_key: Option<String>,
    ) {
        if self.push.busy == PushBusy::Unsubscribing {
            return;
        }
        if let Some(old_endpoint) = self.push.replace_other_host_endpoint.take() {
            self.mark_moved_push_superseded(&old_endpoint);
        }
        let normalized_key = application_server_key
            .or_else(|| self.push.pending_public_key.clone())
            .map(|k| push_storage::normalize_b64url(&k))
            .filter(|k| !k.is_empty());
        self.push.active_subscription = Some(ActiveSubscription {
            subscription: subscription.clone(),
            origin: origin.clone(),
            application_server_key: normalized_key.clone(),
        });
        let kind = if self.push.busy == PushBusy::Subscribing {
            SubscribeKind::Initial
        } else {
            SubscribeKind::PrivacyUpdate
        };
        self.send_push_subscribe(subscription, origin, normalized_key, kind);
    }

    fn send_push_subscribe(
        &mut self,
        subscription: PushSubscription,
        origin: String,
        sent_public_key: Option<String>,
        kind: SubscribeKind,
    ) {
        if kind == SubscribeKind::PrivacyUpdate {
            self.push.generation = self.push.generation.wrapping_add(1);
        }
        let generation = self.push.generation;
        let hide_content = self.push.hide_content;
        let sent_endpoint = subscription.endpoint.clone();
        self.push.subscribe_in_flight = Some(SubscribeOp {
            kind,
            generation,
            sent_hide_content: hide_content,
            sent_endpoint,
            sent_public_key,
        });
        self.push.hide_content_sync_needed = false;
        let payload = serde_json::to_value(PushSubscribePayload {
            subscription,
            origin,
            hide_content,
            kinds: None,
        })
        .expect("PushSubscribePayload serializes");
        self.command(WsRequestType::PushSubscribe, payload, Pending::PushSubscribe(generation));
    }

    pub(crate) fn push_subscribe_replied(
        &mut self,
        generation: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        if !self.push.subscribe_in_flight.as_ref().is_some_and(|op| op.generation == generation) {
            log::debug!("[push] ignoring stale push.subscribe reply (gen {generation})");
            return;
        }
        let op = self.push.subscribe_in_flight.take().expect("checked in-flight op");

        if self.push.unsubscribe_pending && self.push.busy == PushBusy::Unsubscribing {
            if let Ok(Some(value)) = result
                && let Ok(reply) = serde_json::from_value::<PushSubscribeReply>(value)
            {
                self.push.subscription_id = Some(reply.id);
                if !op.sent_endpoint.is_empty() {
                    self.push.subscription_endpoint = Some(op.sent_endpoint.clone());
                }
                if op.kind == SubscribeKind::PrivacyUpdate {
                    self.push.confirmed_hide_content = Some(op.sent_hide_content);
                    self.persist_hide_content_best_effort(op.sent_hide_content);
                }
            } else if op.kind == SubscribeKind::PrivacyUpdate {
                self.push.confirmed_hide_content = None;
            }
            self.send_push_unsubscribe();
            return;
        }

        if generation != self.push.generation {
            log::debug!("[push] ignoring obsolete push.subscribe reply (gen {generation})");
            return;
        }

        match result {
            Ok(Some(value)) => match serde_json::from_value::<PushSubscribeReply>(value) {
                Ok(reply) => {
                    let Some(host_id) = self.current_host_id() else {
                        log::warn!("[push] push.subscribe succeeded without authenticated host id");
                        self.fail_subscribe(
                            op,
                            "AUTH_HOST_UNKNOWN",
                            "Could not determine authenticated host for push subscription.".into(),
                        );
                        return;
                    };
                    let endpoint = op.sent_endpoint.clone();
                    log::info!("[push] push subscription registered with host");
                    self.push.subscription_id = Some(reply.id.clone());
                    self.push.subscription_endpoint =
                        (!endpoint.is_empty()).then_some(endpoint.clone());
                    self.push.confirmed_hide_content = Some(op.sent_hide_content);
                    self.push.superseded_by = None;
                    self.push.active_other_host = None;
                    self.push.pending_move_confirm = None;
                    self.push.busy = PushBusy::Idle;
                    self.push.error = None;

                    let mut persist_err = None;
                    if !endpoint.is_empty() {
                        let existing_record = push_storage::read_subscription_for_host(
                            self.push.store.as_ref(),
                            &host_id,
                        );
                        let public_key = op
                            .sent_public_key
                            .clone()
                            .or_else(|| existing_record.as_ref().and_then(|r| r.public_key.clone()));
                        let host_name = Some(self.resolve_host_display_name(
                            &host_id,
                            existing_record.as_ref().and_then(|r| r.host_name.as_deref()),
                        ));
                        let record = StoredPushSubscription {
                            host_id: host_id.clone(),
                            id: reply.id.clone(),
                            endpoint,
                            hide_content: op.sent_hide_content,
                            public_key,
                            host_name,
                            superseded_by_host_id: None,
                            superseded_by_host_name: None,
                        };
                        if let Err(err) =
                            push_storage::write_subscription(self.push.store.as_ref(), &record)
                        {
                            log::warn!("[push] could not persist host subscription record: {err}");
                            persist_err = Some(err);
                        }
                    }
                    if let Err(err) = push_storage::save_hide_content_for_host(
                        self.push.store.as_ref(),
                        Some(&host_id),
                        op.sent_hide_content,
                    ) {
                        log::warn!("[push] could not persist hideContent preference: {err}");
                        persist_err.get_or_insert(err);
                    }
                    if let Some(err) = persist_err {
                        self.push.error =
                            Some(format!("Could not save push preferences locally: {err}"));
                    }

                    if self.push.confirmed_hide_content != Some(self.push.hide_content) {
                        self.push.hide_content_sync_needed = true;
                        self.maybe_flush_hide_content_sync();
                    }
                }
                Err(_) => {
                    log::warn!("[push] unreadable push.subscribe reply");
                    self.fail_subscribe(
                        op,
                        "UNREADABLE_REPLY",
                        "Host returned an invalid push subscription id".into(),
                    );
                }
            },
            Ok(None) => {
                log::warn!("[push] empty push.subscribe reply");
                self.fail_subscribe(
                    op,
                    "EMPTY_REPLY",
                    "Host returned an empty push subscription reply".into(),
                );
            }
            Err(error) => {
                log::warn!("[push] push.subscribe refused: {}", error.code);
                if let Some(approval) = device_approval_from_error(&error.code) {
                    self.push.approval = approval;
                }
                self.fail_subscribe(op, &error.code, error.message);
            }
        }
    }

    fn fail_subscribe(&mut self, op: SubscribeOp, error_code: &str, message: String) {
        if op.kind == SubscribeKind::PrivacyUpdate {
            if is_definite_prewrite_rejection(error_code)
                && let Some(confirmed) = self.push.confirmed_hide_content
            {
                self.push.hide_content = confirmed;
                self.push.hide_content_sync_needed = false;
                self.persist_hide_content_best_effort(confirmed);
                self.push.error = Some(message);
            } else {
                // Ambiguous failure (e.g. PUSH_STORAGE / transport / unreadable reply):
                // the host may have applied the write, so never claim the old value is confirmed.
                self.push.confirmed_hide_content = None;
                self.push.hide_content_sync_needed = false;
                self.push.error = Some(format!(
                    "Notification privacy is unconfirmed on the host: {message}"
                ));
            }
        } else {
            self.push.busy = PushBusy::Idle;
            self.push.error = Some(message);
        }
    }

    pub(crate) fn push_unsubscribe_replied(
        &mut self,
        generation: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        if generation != self.push.generation || self.push.busy != PushBusy::Unsubscribing {
            log::debug!("[push] ignoring stale push.unsubscribe reply (gen {generation})");
            return;
        }
        match result {
            Ok(_) => self.finish_browser_unsubscribe(),
            Err(error) if error.code == "PUSH_NOT_FOUND" => self.finish_browser_unsubscribe(),
            Err(error) => {
                log::warn!("[push] push.unsubscribe failed: {}", error.code);
                if let Some(approval) = device_approval_from_error(&error.code) {
                    self.push.approval = approval;
                }
                self.push.busy = PushBusy::Idle;
                if let Some(confirmed) = self.push.confirmed_hide_content
                    && self.push.hide_content != confirmed
                {
                    self.push.hide_content = confirmed;
                    self.persist_hide_content_best_effort(confirmed);
                }
                self.push.error = Some(error.message);
            }
        }
    }

    fn finish_browser_unsubscribe(&mut self) {
        let host_id = self.current_host_id();
        let removed_endpoint = self.push.subscription_endpoint.take().or_else(|| {
            host_id
                .as_deref()
                .and_then(|id| push_storage::read_subscription_for_host(self.push.store.as_ref(), id))
                .map(|r| r.endpoint)
        });
        self.push.subscription_id = None;
        self.push.confirmed_hide_content = None;
        self.push.hide_content_sync_needed = false;
        self.push.unsubscribe_pending = false;

        if let Some(host_id) = host_id.as_deref() {
            if let Err(err) =
                push_storage::clear_subscription_for_host(self.push.store.as_ref(), host_id)
            {
                log::warn!("[push] could not clear stored host subscription: {err}");
            }
            self.persist_hide_content_best_effort(self.push.hide_content);
        }

        // Preserve the shared browser PushSubscription whenever another host owns the same
        // endpoint, or when the browser endpoint does not match this host's stored endpoint.
        let browser_endpoint =
            self.push.active_subscription.as_ref().map(|a| a.subscription.endpoint.as_str());
        let endpoint_matches_browser = match (removed_endpoint.as_deref(), browser_endpoint) {
            (Some(removed), Some(browser)) => removed == browser,
            (Some(_), None) => true,
            (None, _) => false,
        };
        let shared_with_other_host = match (host_id.as_deref(), removed_endpoint.as_deref()) {
            (Some(id), Some(ep)) => {
                push_storage::has_other_endpoint_owner(self.push.store.as_ref(), id, ep)
            }
            _ => false,
        };

        if !endpoint_matches_browser || shared_with_other_host {
            log::info!(
                "[push] preserving browser PushSubscription (shared or owned by another host)"
            );
            self.push.busy = PushBusy::Idle;
            return;
        }

        self.push.active_subscription = None;
        if !bridge::unsubscribe(removed_endpoint.as_deref(), self.push.inbox.clone(), self.waker.clone())
        {
            self.push.busy = PushBusy::Idle;
        }
    }

    fn persist_hide_content_best_effort(&mut self, hide: bool) {
        let host_id = self.push.env.is_web.then(|| self.current_host_id()).flatten();
        if let Err(err) =
            push_storage::save_hide_content_for_host(self.push.store.as_ref(), host_id.as_deref(), hide)
        {
            log::warn!("[push] could not save notification privacy preference: {err}");
            if self.push.error.is_none() {
                self.push.error = Some(format!(
                    "Could not save notification privacy preference locally: {err}"
                ));
            }
        }
    }

    /// Update desired `hideContent` (default `true`). Applies immediately on native desktop and
    /// unsubscribed web; while subscribed on web, the UI continues showing only the host-confirmed
    /// value until `push.subscribe` succeeds.
    pub fn push_set_hide_content(&mut self, hide: bool) {
        let needs_confirm = self.push.env.is_web
            && self.push.subscription_id.is_some()
            && self.push.confirmed_hide_content != Some(hide);
        if self.push.hide_content == hide && !needs_confirm {
            return;
        }
        self.push.hide_content = hide;
        log::info!("[push] hideContent requested: {hide}");
        match self.push_status() {
            PushStatus::On => {
                self.push.error = None;
                self.push.hide_content_sync_needed =
                    self.push.confirmed_hide_content != Some(self.push.hide_content);
                self.maybe_flush_hide_content_sync();
            }
            PushStatus::Subscribing if self.push.subscribe_in_flight.is_some() => {
                self.push.hide_content_sync_needed = true;
            }
            _ if self.push.env.is_web && self.push.subscription_id.is_some() => {
                self.revert_unapplied_hide_content(
                    "Could not update notification privacy on the host while push notifications are unavailable."
                        .into(),
                );
            }
            _ => {
                self.push.hide_content_sync_needed = false;
                self.push.error = None;
                let host_id = self.push.env.is_web.then(|| self.current_host_id()).flatten();
                if let Err(err) = push_storage::save_hide_content_for_host(
                    self.push.store.as_ref(),
                    host_id.as_deref(),
                    hide,
                ) {
                    log::warn!("[push] could not save notification privacy preference: {err}");
                    self.push.error = Some(format!(
                        "Could not save notification privacy preference: {err}"
                    ));
                }
            }
        }
    }

    pub(crate) fn revert_unapplied_hide_content(&mut self, message: String) {
        if let Some(confirmed) = self.push.confirmed_hide_content {
            self.push.hide_content = confirmed;
            self.persist_hide_content_best_effort(confirmed);
        }
        self.push.hide_content_sync_needed = false;
        self.push.error = Some(message);
    }

    pub(crate) fn maybe_flush_hide_content_sync(&mut self) {
        if self.push_status() != PushStatus::On || self.push.subscribe_in_flight.is_some() {
            return;
        }
        if self.push.confirmed_hide_content == Some(self.push.hide_content) {
            self.push.hide_content_sync_needed = false;
            return;
        }
        if !self.push.hide_content_sync_needed {
            return;
        }
        if let Some(active) = self.push.active_subscription.clone() {
            let matches_host = self
                .push
                .subscription_endpoint
                .as_deref()
                .is_none_or(|ep| ep == active.subscription.endpoint);
            if matches_host {
                self.send_push_subscribe(
                    active.subscription,
                    active.origin,
                    active.application_server_key,
                    SubscribeKind::PrivacyUpdate,
                );
            }
        } else if self.push.env.permission != PermissionState::Granted {
            self.revert_unapplied_hide_content(
                "Could not update notification privacy on the host because notification permission is not granted."
                    .into(),
            );
        } else if self.push.existing_lookup_failed {
            self.push.existing_lookup_failed = false;
            self.push.existing_lookup_retries = 0;
            bridge::check_existing(self.push.inbox.clone(), self.waker.clone());
        }
    }

    /// Drain async browser push bridge replies and advance the bounded deep-link fallback timer.
    pub(crate) fn push_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let mut changed = false;
        let events = drain_inbox(&self.push.inbox);
        if !events.is_empty() {
            changed = true;
            for event in events {
                match event {
                    BridgeEvent::Permission(permission) => {
                        self.push.permission_pending = false;
                        self.push.env.permission = permission;
                        if permission == PermissionState::Granted {
                            self.maybe_start_browser_subscribe();
                        } else if self.push.busy == PushBusy::Subscribing {
                            log::info!("[push] notification permission not granted");
                            self.push.busy = PushBusy::Idle;
                            self.push.pending_vapid_key = None;
                        }
                    }
                    BridgeEvent::Existing(result) => self.push_existing_discovered(result),
                    BridgeEvent::Subscribed(Ok(active)) => {
                        self.push.env.permission = PermissionState::Granted;
                        if self.push.busy == PushBusy::Subscribing {
                            self.push_browser_subscribed_with_key(
                                active.subscription,
                                active.origin,
                                active.application_server_key,
                            );
                        }
                    }
                    BridgeEvent::Subscribed(Err((code, message, endpoint))) => {
                        if self.push.busy != PushBusy::Subscribing {
                            continue;
                        }
                        if code == "key_mismatch"
                            && let Some(vapid_key) = self.push.pending_public_key.clone()
                        {
                            self.push.replace_other_host_endpoint = None;
                            let old_endpoint = endpoint.unwrap_or_default();
                            let other_host = self
                                .current_host_id()
                                .and_then(|id| self.resolve_other_active_host_ref(&id, &old_endpoint))
                                .unwrap_or_else(|| PushHostRef {
                                    host_id: String::new(),
                                    host_name: "another host".into(),
                                });
                            self.open_move_push_confirm(other_host, vapid_key, old_endpoint);
                            continue;
                        }
                        if code == "subscribe_failed_after_unsubscribe" {
                            let removed = endpoint
                                .or_else(|| self.push.replace_other_host_endpoint.clone());
                            if let Some(old_ep) = removed.as_deref().filter(|s| !s.is_empty()) {
                                if self
                                    .push
                                    .active_subscription
                                    .as_ref()
                                    .is_some_and(|a| a.subscription.endpoint == old_ep)
                                {
                                    self.push.active_subscription = None;
                                }
                                self.mark_moved_push_superseded(old_ep);
                                self.refresh_other_host_status();
                            }
                        }
                        log::warn!("[push] browser push subscribe failed ({code}): {message}");
                        if code == "denied" {
                            self.push.env.permission = PermissionState::Denied;
                        } else {
                            self.push.error = Some(message);
                        }
                        self.push.busy = PushBusy::Idle;
                        self.push.pending_vapid_key = None;
                        self.push.replace_other_host_endpoint = None;
                    }
                    BridgeEvent::Unsubscribed(result) => {
                        if let Err(message) = result {
                            log::warn!("[push] browser push unsubscribe warning: {message}");
                            self.push.error = Some(format!(
                                "Push notifications were disabled on the host, but browser cleanup failed: {message}"
                            ));
                        }
                        if self.push.busy == PushBusy::Unsubscribing {
                            self.push.busy = PushBusy::Idle;
                        }
                    }
                    BridgeEvent::DeepLink(target) => {
                        self.push_deep_link_receive(target, now);
                    }
                }
            }
        }
        let (dl_changed, next_wake) = self.deep_link_tick(now);
        (changed || dl_changed, next_wake)
    }
}
